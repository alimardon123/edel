/* Opening files from inside a Flatpak sandbox, through the desktop's portal.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-portal.h"

#include <errno.h>
#include <fcntl.h>
#include <glib/gi18n.h>
#include <gio/gio.h>
#include <gio/gunixfdlist.h>

#include <eel/eel-stock-dialogs.h>

gboolean
nemo_portal_needed (void)
{
	static int needed = -1;

	if (needed < 0) {
		needed = g_file_test ("/.flatpak-info", G_FILE_TEST_EXISTS);
	}
	return needed;
}

static void
tell (const char *path, const char *why)
{
	char *name, *words;

	name = g_filename_display_basename (path);
	words = g_strdup_printf (_("Could not display \"%s\"."), name);
	eel_show_error_dialog (words, why, NULL);
	g_free (words);
	g_free (name);
}

static void
opened (GObject *source, GAsyncResult *result, gpointer data)
{
	g_autofree char *path = data;
	g_autoptr (GError) error = NULL;
	g_autoptr (GVariant) reply = NULL;

	reply = g_dbus_connection_call_with_unix_fd_list_finish (G_DBUS_CONNECTION (source),
								  NULL, result, &error);
	if (reply == NULL) {
		g_dbus_error_strip_remote_error (error);
		tell (path, error->message);
	}
}

gboolean
nemo_portal_open (const char *uri, gboolean ask)
{
	g_autofree char *path = NULL;
	g_autoptr (GFile) file = NULL;
	g_autoptr (GDBusConnection) bus = NULL;
	g_autoptr (GUnixFDList) fds = NULL;
	g_autoptr (GError) error = NULL;
	GVariantBuilder options;
	gboolean writable = TRUE;
	int fd;

	if (!nemo_portal_needed ()) {
		return FALSE;
	}
	/* what is on a server or in an archive has a path in GVfs's own folder */
	file = g_file_new_for_uri (uri);
	path = g_file_get_path (file);
	if (path == NULL) {
		return FALSE;
	}

	/* the app may write the file only where the person may */
	fd = open (path, O_RDWR | O_CLOEXEC | O_NONBLOCK);
	if (fd < 0) {
		writable = FALSE;
		fd = open (path, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
	}
	if (fd < 0) {
		tell (path, g_strerror (errno));
		return TRUE;
	}
	fds = g_unix_fd_list_new_from_array (&fd, 1);

	bus = g_bus_get_sync (G_BUS_TYPE_SESSION, NULL, &error);
	if (bus == NULL) {
		tell (path, error->message);
		return TRUE;
	}
	g_variant_builder_init (&options, G_VARIANT_TYPE_VARDICT);
	g_variant_builder_add (&options, "{sv}", "ask", g_variant_new_boolean (ask));
	g_variant_builder_add (&options, "{sv}", "writable", g_variant_new_boolean (writable));
	g_dbus_connection_call_with_unix_fd_list (bus,
						  "org.freedesktop.portal.Desktop",
						  "/org/freedesktop/portal/desktop",
						  "org.freedesktop.portal.OpenURI",
						  "OpenFile",
						  g_variant_new ("(sha{sv})", "", 0, &options),
						  G_VARIANT_TYPE ("(o)"),
						  G_DBUS_CALL_FLAGS_NONE, -1, fds, NULL,
						  opened, g_steal_pointer (&path));
	return TRUE;
}

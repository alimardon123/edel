/* The desktop's colours, light or dark, followed while Nemo runs.
 *
 * GTK 3 knows no colour scheme, so Nemo asks the settings portal, as GTK 4
 * does, and draws with one of the four stylesheets shipped beside it:
 * look-light.css, look-dark.css and their -high twins for high contrast.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-look.h"

#include <gtk/gtk.h>

#define PORTAL "org.freedesktop.portal.Desktop"
#define PORTAL_PATH "/org/freedesktop/portal/desktop"
#define PORTAL_SETTINGS "org.freedesktop.portal.Settings"
#define APPEARANCE "org.freedesktop.appearance"
/* a portal that does not answer holds the first window no longer than this */
#define WAIT_MS 1000

static GtkCssProvider *look = NULL;
static guint32 scheme = 0;
static guint32 contrast = 0;
static double accent[3] = { -1, -1, -1 };

/* Keeps one setting; FALSE when it is none of ours. */
static gboolean
keep (const char *key, GVariant *value)
{
	if (g_str_equal (key, "color-scheme") && g_variant_is_of_type (value, G_VARIANT_TYPE_UINT32)) {
		scheme = g_variant_get_uint32 (value);
	} else if (g_str_equal (key, "contrast") && g_variant_is_of_type (value, G_VARIANT_TYPE_UINT32)) {
		contrast = g_variant_get_uint32 (value);
	} else if (g_str_equal (key, "accent-color") && g_variant_is_of_type (value, G_VARIANT_TYPE ("(ddd)"))) {
		g_variant_get (value, "(ddd)", &accent[0], &accent[1], &accent[2]);
	} else {
		return FALSE;
	}
	return TRUE;
}

static void
draw (void)
{
	g_autofree char *file = NULL;
	g_autoptr (GString) css = NULL;
	g_autoptr (GError) error = NULL;
	gboolean dark = scheme == 1;

	g_object_set (gtk_settings_get_default (), "gtk-application-prefer-dark-theme", dark, NULL);

	file = g_strdup_printf ("%s/look-%s%s.css", NEMO_DATADIR,
				dark ? "dark" : "light", contrast == 1 ? "-high" : "");
	css = g_string_new (NULL);
	g_string_append_printf (css, "@import url(\"file://%s\");\n", file);
	/* values outside 0 to 1 say that the person chose no accent */
	if (accent[0] >= 0 && accent[0] <= 1 && accent[1] >= 0 && accent[1] <= 1 &&
	    accent[2] >= 0 && accent[2] <= 1) {
		g_string_append_printf (css, "@define-color accent_bg_color rgb(%d,%d,%d);\n",
					(int) (accent[0] * 255 + 0.5),
					(int) (accent[1] * 255 + 0.5),
					(int) (accent[2] * 255 + 0.5));
	}
	if (!gtk_css_provider_load_from_data (look, css->str, -1, &error)) {
		g_warning ("%s was not read: %s", file, error->message);
	}
}

static void
changed (GDBusConnection *bus,
	 const char *sender,
	 const char *path,
	 const char *interface,
	 const char *signal,
	 GVariant *parameters,
	 gpointer data)
{
	const char *key;
	g_autoptr (GVariant) value = NULL;

	g_variant_get (parameters, "(&s&sv)", NULL, &key, &value);
	if (keep (key, value)) {
		draw ();
	}
}

void
nemo_look_follow (void)
{
	g_autoptr (GDBusConnection) bus = NULL;
	g_autoptr (GVariant) reply = NULL;
	const char *names[] = { APPEARANCE, NULL };

	if (look != NULL) {
		return;
	}
	/* a password window has the desktop's title bar like every other, not
	 * GTK's row of buttons in place of one */
	g_object_set (gtk_settings_get_default (), "gtk-dialogs-use-header", FALSE, NULL);
	/* the desktop's glyphs, before Nemo's own of the same names */
	gtk_icon_theme_prepend_search_path (gtk_icon_theme_get_default (), NEMO_DATADIR "/icons");

	look = gtk_css_provider_new ();
	gtk_style_context_add_provider_for_screen (gdk_screen_get_default (),
						   GTK_STYLE_PROVIDER (look),
						   GTK_STYLE_PROVIDER_PRIORITY_APPLICATION + 1);

	bus = g_bus_get_sync (G_BUS_TYPE_SESSION, NULL, NULL);
	if (bus != NULL) {
		/* listen first, so no change falls between the two; the subscription
		 * and its connection live as long as Nemo */
		g_dbus_connection_signal_subscribe (g_object_ref (bus), PORTAL, PORTAL_SETTINGS,
						    "SettingChanged", PORTAL_PATH, APPEARANCE,
						    G_DBUS_SIGNAL_FLAGS_NONE, changed, NULL, NULL);
		reply = g_dbus_connection_call_sync (bus, PORTAL, PORTAL_PATH, PORTAL_SETTINGS, "ReadAll",
						     g_variant_new ("(^as)", names),
						     G_VARIANT_TYPE ("(a{sa{sv}})"),
						     G_DBUS_CALL_FLAGS_NONE, WAIT_MS, NULL, NULL);
	}
	if (reply != NULL) {
		g_autoptr (GVariantIter) spaces = NULL;
		GVariantIter *keys;

		g_variant_get (reply, "(a{sa{sv}})", &spaces);
		while (g_variant_iter_loop (spaces, "{&sa{sv}}", NULL, &keys)) {
			const char *key;
			GVariant *value;

			while (g_variant_iter_loop (keys, "{&sv}", &key, &value)) {
				keep (key, value);
			}
		}
	}
	draw ();
}

/* The desktop's own menu icons, by the names of Nemo's actions; they are
 * written into the icon theme from Edel OS's design/icons. */
static const struct {
	const char *action;
	const char *icon;
} menu_icons[] = {
	{ "Open", "edel-open-symbolic" },
	{ "OpenInNewTab", "edel-tab-new-symbolic" },
	{ "OpenAlternate", "edel-window-new-symbolic" },
	{ "Open With", "edel-grid-symbolic" },
	{ "OtherApplication1", "edel-grid-symbolic" },
	{ "OtherApplication2", "edel-grid-symbolic" },
	{ "OpenContainingFolder", "edel-folder-symbolic" },
	{ "FollowSymbolicLink", "edel-folder-symbolic" },
	{ "Cut", "edel-cut-symbolic" },
	{ "Copy", "edel-copy-symbolic" },
	{ "Copy as path", "edel-link-symbolic" },
	{ "Paste", "edel-paste-symbolic" },
	{ "Paste Files Into", "edel-paste-symbolic" },
	{ "Rename", "edel-edit-symbolic" },
	{ "Trash", "edel-trash-symbolic" },
	{ "Delete", "edel-close-symbolic" },
	{ "Empty Trash", "edel-trash-symbolic" },
	{ "Restore From Trash", "edel-back-symbolic" },
	{ "Pin to side list", "edel-pin-symbolic" },
	{ "Unpin from side list", "edel-unpin-symbolic" },
	{ "Add to desktop", "edel-page-displays-symbolic" },
	{ "Remove from desktop", "edel-close-symbolic" },
	{ "Properties", "edel-info-symbolic" },
	{ "Reload", "edel-restart-symbolic" },
	{ "New Empty Document", "edel-plus-symbolic" },
	{ "New Documents", "edel-document-symbolic" },
	{ "New Folder", "edel-folder-new-symbolic" },
	{ "New Tab", "edel-tab-new-symbolic" },
	{ "New Window", "edel-window-new-symbolic" },
	{ "Side list", "edel-side-list-symbolic" },
	{ "Arrange Items", "edel-sort-symbolic" },
};

void
nemo_look_menu (GtkWidget *menu)
{
	GList *rows = gtk_container_get_children (GTK_CONTAINER (menu)), *l;

	for (l = rows; l != NULL; l = l->next) {
		GtkAction *action = GTK_IS_IMAGE_MENU_ITEM (l->data) ?
			gtk_activatable_get_related_action (GTK_ACTIVATABLE (l->data)) : NULL;
		guint i;

		for (i = 0; action != NULL && i < G_N_ELEMENTS (menu_icons); i++) {
			if (g_str_equal (gtk_action_get_name (action), menu_icons[i].action)) {
				gtk_action_set_icon_name (action, menu_icons[i].icon);
				gtk_image_menu_item_set_always_show_image (l->data, TRUE);
				break;
			}
		}
	}
	g_list_free (rows);
}

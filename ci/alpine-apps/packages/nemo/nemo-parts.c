/* Three small parts of the window in Edel OS's look: the folder's name above
 * the files, the disk at the foot of the side list, and the button for more.
 *
 * They hold no colour, size or space of their own: look.css.in gives each by
 * its style class, from the desktop's design tokens.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-parts.h"

#include <glib/gi18n.h>

#include "nemo-look.h"
#include "nemo-window-slot.h"

static GtkWidget *
label_new (const char *class)
{
	GtkWidget *label = gtk_label_new (NULL);

	gtk_label_set_xalign (GTK_LABEL (label), 0);
	gtk_label_set_ellipsize (GTK_LABEL (label), PANGO_ELLIPSIZE_END);
	gtk_style_context_add_class (gtk_widget_get_style_context (label), class);
	gtk_widget_show (label);
	return label;
}

/* the folder's name */

GtkWidget *
nemo_parts_heading_new (void)
{
	GtkWidget *box = gtk_box_new (GTK_ORIENTATION_VERTICAL, 0);
	GtkWidget *title = label_new ("title");
	GtkWidget *count = label_new ("count");

	gtk_style_context_add_class (gtk_widget_get_style_context (box), "files-heading");
	gtk_container_add (GTK_CONTAINER (box), title);
	gtk_container_add (GTK_CONTAINER (box), count);
	g_object_set_data (G_OBJECT (box), "title", title);
	g_object_set_data (G_OBJECT (box), "count", count);
	gtk_widget_show (box);
	return box;
}

void
nemo_parts_heading_set_title (GtkWidget *heading, const char *title)
{
	gtk_label_set_text (g_object_get_data (G_OBJECT (heading), "title"), title);
}

void
nemo_parts_heading_set_count (GtkWidget *heading, guint folders, guint files, gboolean known)
{
	g_autofree char *of_folders = g_strdup_printf (ngettext ("%'u folder", "%'u folders", folders), folders);
	g_autofree char *of_files = g_strdup_printf (ngettext ("%'u file", "%'u files", files), files);
	g_autofree char *text = NULL;

	if (!known) {
		text = g_strdup (_("Loading..."));
	} else if (folders > 0 && files > 0) {
		text = g_strdup_printf ("%s, %s", of_folders, of_files);
	} else if (folders > 0) {
		text = g_strdup (of_folders);
	} else if (files > 0) {
		text = g_strdup (of_files);
	} else {
		text = g_strdup (_("Folder is empty"));
	}
	gtk_label_set_text (g_object_get_data (G_OBJECT (heading), "count"), text);
}

/* the disk */

typedef struct {
	GtkWidget *bar;
	GtkWidget *room;
	GCancellable *cancel;
} Disk;

static void
disk_free (gpointer data)
{
	Disk *disk = data;

	g_cancellable_cancel (disk->cancel);
	g_object_unref (disk->cancel);
	g_free (disk);
}

static void
disk_read (GObject *home, GAsyncResult *result, gpointer data)
{
	Disk *disk = data;
	g_autoptr (GError) error = NULL;
	g_autoptr (GFileInfo) info = g_file_query_filesystem_info_finish (G_FILE (home), result, &error);
	g_autofree char *left = NULL, *whole = NULL, *text = NULL;
	const char *words;
	guint64 size, room;

	/* a window that has closed took the labels with it */
	if (info == NULL) {
		return;
	}
	size = g_file_info_get_attribute_uint64 (info, G_FILE_ATTRIBUTE_FILESYSTEM_SIZE);
	room = g_file_info_get_attribute_uint64 (info, G_FILE_ATTRIBUTE_FILESYSTEM_FREE);
	if (size == 0 || room > size) {
		return;
	}
	left = g_format_size (room);
	whole = g_format_size (size);
	/* Translators: room left on the disk, "9.7 GB free of 32 GB" */
	words = _("%s free of %s");
	/* Nemo's translators know only the shorter words */
	text = g_str_equal (words, "%s free of %s") && !g_str_equal (_("Free space: %s"), "Free space: %s") ?
		g_strdup_printf (_("Free space: %s"), left) : g_strdup_printf (words, left, whole);
	gtk_label_set_text (GTK_LABEL (disk->room), text);
	gtk_progress_bar_set_fraction (GTK_PROGRESS_BAR (disk->bar), 1.0 - (double) room / size);
}

/* The room changes with copying and deleting, so it is read again when the
 * person comes to the window or opens a folder, and never on a timer. */
static void
disk_look (GtkWidget *part)
{
	Disk *disk = g_object_get_data (G_OBJECT (part), "disk");
	g_autoptr (GFile) home = g_file_new_for_path (g_get_home_dir ());

	g_file_query_filesystem_info_async (home,
					    G_FILE_ATTRIBUTE_FILESYSTEM_SIZE "," G_FILE_ATTRIBUTE_FILESYSTEM_FREE,
					    G_PRIORITY_LOW, disk->cancel, disk_read, disk);
}

static void
disk_window_active (GtkWindow *window, GParamSpec *spec, GtkWidget *part)
{
	if (gtk_window_is_active (window)) {
		disk_look (part);
	}
}

static void
disk_clicked (GtkButton *part, NemoWindow *window)
{
	g_autoptr (GFile) root = g_file_new_for_uri ("file:///");

	nemo_window_slot_open_location (nemo_window_get_active_slot (window), root, 0);
}

GtkWidget *
nemo_parts_disk_new (NemoWindow *window)
{
	GtkWidget *part = gtk_button_new ();
	GtkWidget *rows = gtk_box_new (GTK_ORIENTATION_VERTICAL, 0);
	GtkWidget *head = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);
	GtkWidget *name = label_new ("name");
	Disk *disk = g_new0 (Disk, 1);

	disk->cancel = g_cancellable_new ();
	disk->bar = gtk_progress_bar_new ();
	disk->room = label_new ("room");
	gtk_label_set_text (GTK_LABEL (name), _("My Computer"));

	gtk_container_add (GTK_CONTAINER (head),
			   gtk_image_new_from_icon_name ("edel-disk-symbolic", GTK_ICON_SIZE_MENU));
	gtk_container_add (GTK_CONTAINER (head), name);
	gtk_container_add (GTK_CONTAINER (rows), head);
	gtk_container_add (GTK_CONTAINER (rows), disk->bar);
	gtk_container_add (GTK_CONTAINER (rows), disk->room);
	gtk_container_add (GTK_CONTAINER (part), rows);
	gtk_widget_set_tooltip_text (part, _("File System"));
	gtk_style_context_add_class (gtk_widget_get_style_context (part), "disk-foot");
	gtk_style_context_add_class (gtk_widget_get_style_context (part), GTK_STYLE_CLASS_FLAT);
	g_object_set_data_full (G_OBJECT (part), "disk", disk, disk_free);

	g_signal_connect (part, "clicked", G_CALLBACK (disk_clicked), window);
	g_signal_connect_object (window, "notify::is-active", G_CALLBACK (disk_window_active), part, 0);
	g_signal_connect_object (window, "loading-uri", G_CALLBACK (disk_look), part, G_CONNECT_SWAPPED);
	disk_look (part);
	gtk_widget_show_all (part);
	return part;
}

/* more */

static void
more_clicked (GtkButton *button, gpointer data)
{
	GtkWidget *window = gtk_widget_get_toplevel (GTK_WIDGET (button));
	GtkWidget *menu;

	if (!NEMO_IS_WINDOW (window)) {
		return;
	}
	menu = gtk_ui_manager_get_widget (nemo_window_get_ui_manager (NEMO_WINDOW (window)), "/MoreMenu");
	nemo_look_menu (menu);
	gtk_menu_popup_at_widget (GTK_MENU (menu), GTK_WIDGET (button),
				  GDK_GRAVITY_SOUTH_EAST, GDK_GRAVITY_NORTH_EAST, NULL);
}

GtkWidget *
nemo_parts_more_button_new (void)
{
	GtkWidget *button = gtk_button_new_from_icon_name ("edel-more-symbolic", GTK_ICON_SIZE_MENU);

	gtk_widget_set_tooltip_text (button, _("Menu"));
	gtk_widget_set_can_focus (button, FALSE);
	gtk_style_context_add_class (gtk_widget_get_style_context (button), GTK_STYLE_CLASS_FLAT);
	gtk_style_context_add_class (gtk_widget_get_style_context (button), "round");
	g_signal_connect (button, "clicked", G_CALLBACK (more_clicked), NULL);
	return button;
}

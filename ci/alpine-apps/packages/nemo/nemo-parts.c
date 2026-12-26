/* The small parts of the window in Edel OS's look: the folder's name above
 * the files with the New button, the disk at the foot of the side list, the
 * button for more, and the plus after the tabs.
 *
 * They hold no colour, size or space of their own: look.css.in gives each by
 * its style class, from the desktop's design tokens.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-parts.h"

#include <glib/gi18n.h>

#include "nemo-look.h"
#include "nemo-view.h"
#include "nemo-window-pane.h"
#include "nemo-window-private.h"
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

/* The window's popup NAME, under BUTTON and in line with its far edge. */
static void
menu_below (GtkWidget *button, const char *name)
{
	GtkWidget *window = gtk_widget_get_toplevel (button);
	GtkWidget *menu;

	if (!NEMO_IS_WINDOW (window)) {
		return;
	}
	menu = gtk_ui_manager_get_widget (nemo_window_get_ui_manager (NEMO_WINDOW (window)), name);
	nemo_look_menu (menu);
	gtk_menu_popup_at_widget (GTK_MENU (menu), button,
				  GDK_GRAVITY_SOUTH_EAST, GDK_GRAVITY_NORTH_EAST, NULL);
}

/* With two folders side by side, a button acts on the one it stands in. */
static void
come_to (GtkWidget *button, GType type)
{
	GtkWidget *window = gtk_widget_get_toplevel (button);
	GtkWidget *place = gtk_widget_get_ancestor (button, type);

	if (!NEMO_IS_WINDOW (window) || place == NULL) {
		return;
	}
	if (NEMO_IS_WINDOW_SLOT (place)) {
		nemo_window_set_active_slot (NEMO_WINDOW (window), NEMO_WINDOW_SLOT (place));
	} else {
		nemo_window_set_active_pane (NEMO_WINDOW (window), NEMO_WINDOW_PANE (place));
	}
}

/* the folder's name, and New */

static void
new_clicked (GtkButton *button, gpointer data)
{
	NemoWindowSlot *slot;

	come_to (GTK_WIDGET (button), NEMO_TYPE_WINDOW_SLOT);
	slot = NEMO_WINDOW_SLOT (gtk_widget_get_ancestor (GTK_WIDGET (button), NEMO_TYPE_WINDOW_SLOT));
	/* what can be made here, now and not at the last change of selection */
	if (slot->content_view != NULL) {
		nemo_view_update_menus (slot->content_view);
	}
	menu_below (GTK_WIDGET (button), "/NewMenu");
}

static GtkWidget *
new_button_new (void)
{
	GtkWidget *button = gtk_button_new ();
	GtkWidget *row = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);

	gtk_container_add (GTK_CONTAINER (row),
			   gtk_image_new_from_icon_name ("edel-plus-symbolic", GTK_ICON_SIZE_MENU));
	gtk_container_add (GTK_CONTAINER (row), gtk_label_new (_("New")));
	gtk_container_add (GTK_CONTAINER (button), row);
	gtk_widget_set_valign (button, GTK_ALIGN_CENTER);
	gtk_style_context_add_class (gtk_widget_get_style_context (button), "new");
	/* a click leaves the keys with the files */
	gtk_widget_set_focus_on_click (button, FALSE);
	g_signal_connect (button, "clicked", G_CALLBACK (new_clicked), NULL);
	gtk_widget_show_all (button);
	return button;
}

GtkWidget *
nemo_parts_heading_new (void)
{
	GtkWidget *box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);
	GtkWidget *words = gtk_box_new (GTK_ORIENTATION_VERTICAL, 0);
	GtkWidget *title = label_new ("title");
	GtkWidget *count = label_new ("count");
	GtkWidget *new = new_button_new ();

	gtk_style_context_add_class (gtk_widget_get_style_context (box), "files-heading");
	gtk_container_add (GTK_CONTAINER (words), title);
	gtk_container_add (GTK_CONTAINER (words), count);
	gtk_widget_show (words);
	gtk_box_pack_start (GTK_BOX (box), words, TRUE, TRUE, 0);
	gtk_box_pack_end (GTK_BOX (box), new, FALSE, FALSE, 0);
	g_object_set_data (G_OBJECT (box), "new", new);
	g_object_set_data (G_OBJECT (box), "title", title);
	g_object_set_data (G_OBJECT (box), "count", count);
	gtk_widget_show (box);
	return box;
}

void
nemo_parts_heading_set_new (GtkWidget *heading, gboolean possible)
{
	gtk_widget_set_visible (g_object_get_data (G_OBJECT (heading), "new"), possible);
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
	menu_below (GTK_WIDGET (button), "/MoreMenu");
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

/* a new tab, a new window */

/* A button with ICON, its words the ones of the menus. */
static GtkWidget *
window_button_new (const char *icon, const char *words, GCallback clicked)
{
	GtkWidget *button = gtk_button_new_from_icon_name (icon, GTK_ICON_SIZE_MENU);
	/* the menus' own words, which mark the letter for the keyboard */
	char **parts = g_strsplit (words, "_", 2);
	g_autofree char *plain = g_strjoinv ("", parts);

	g_strfreev (parts);
	gtk_widget_set_tooltip_text (button, plain);
	gtk_widget_set_valign (button, GTK_ALIGN_CENTER);
	gtk_style_context_add_class (gtk_widget_get_style_context (button), GTK_STYLE_CLASS_FLAT);
	/* a click leaves the keys with the files */
	gtk_widget_set_focus_on_click (button, FALSE);
	g_signal_connect (button, "clicked", clicked, NULL);
	gtk_widget_show_all (button);
	return button;
}

static void
tab_clicked (GtkButton *button, gpointer data)
{
	GtkWidget *window = gtk_widget_get_toplevel (GTK_WIDGET (button));

	come_to (GTK_WIDGET (button), NEMO_TYPE_WINDOW_PANE);
	if (NEMO_IS_WINDOW (window)) {
		nemo_window_new_tab (NEMO_WINDOW (window));
	}
}

static void
window_clicked (GtkButton *button, gpointer data)
{
	GtkWidget *window = gtk_widget_get_toplevel (GTK_WIDGET (button));

	if (NEMO_IS_WINDOW (window)) {
		gtk_action_activate (gtk_ui_manager_get_action (nemo_window_get_ui_manager (NEMO_WINDOW (window)),
								"/MoreMenu/New Window"));
	}
}

GtkWidget *
nemo_parts_tab_button_new (void)
{
	GtkWidget *button = window_button_new ("edel-plus-symbolic", _("New _Tab"), G_CALLBACK (tab_clicked));

	gtk_style_context_add_class (gtk_widget_get_style_context (button), "new-tab");
	return button;
}

/* Below this the toolbar keeps its room for the path; both are in /MoreMenu. */
#define ROOM_FOR_WINDOW_BUTTONS 540

static gboolean
window_buttons_fit (gpointer data)
{
	GtkWidget *toolbar = gtk_widget_get_ancestor (data, GTK_TYPE_TOOLBAR);

	g_object_set_data (data, "waiting", NULL);
	if (toolbar != NULL) {
		gtk_widget_set_visible (data, gtk_widget_get_allocated_width (toolbar) >= ROOM_FOR_WINDOW_BUTTONS);
	}
	return G_SOURCE_REMOVE;
}

static void
toolbar_sized (GtkWidget *toolbar, GdkRectangle *size, GtkWidget *buttons)
{
	if (gtk_widget_get_visible (buttons) == (size->width >= ROOM_FOR_WINDOW_BUTTONS) ||
	    g_object_get_data (G_OBJECT (buttons), "waiting") != NULL) {
		return;
	}
	/* not in the middle of giving out sizes */
	g_object_set_data (G_OBJECT (buttons), "waiting", buttons);
	gdk_threads_add_idle_full (G_PRIORITY_HIGH_IDLE, window_buttons_fit,
				   g_object_ref (buttons), g_object_unref);
}

GtkWidget *
nemo_parts_window_buttons_new (GtkWidget *toolbar)
{
	GtkWidget *box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);

	gtk_container_add (GTK_CONTAINER (box),
			   window_button_new ("edel-tab-new-symbolic", _("New _Tab"), G_CALLBACK (tab_clicked)));
	gtk_container_add (GTK_CONTAINER (box),
			   window_button_new ("edel-window-new-symbolic", _("New _Window"), G_CALLBACK (window_clicked)));
	gtk_style_context_add_class (gtk_widget_get_style_context (box), "pill");
	/* shown once the toolbar has its width, so a small window opens small */
	gtk_widget_set_no_show_all (box, TRUE);
	g_signal_connect_object (toolbar, "size-allocate", G_CALLBACK (toolbar_sized), box, 0);
	return box;
}

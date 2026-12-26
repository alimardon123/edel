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

#include "nemo-actions.h"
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

/* PART is there while the width of its PLACE has ROOM for it. */

typedef struct {
	GtkWidget *place;
	int room;
	gboolean waiting;
} Room;

static gboolean
room_decide (gpointer part)
{
	Room *room = g_object_get_data (part, "room");

	room->waiting = FALSE;
	if (gtk_widget_is_ancestor (part, room->place)) {
		gtk_widget_set_visible (part, gtk_widget_get_allocated_width (room->place) >= room->room);
	}
	return G_SOURCE_REMOVE;
}

static void
room_changed (GtkWidget *place, GdkRectangle *size, GtkWidget *part)
{
	Room *room = g_object_get_data (G_OBJECT (part), "room");

	if (gtk_widget_get_visible (part) == (size->width >= room->room) || room->waiting) {
		return;
	}
	/* not in the middle of giving out sizes */
	room->waiting = TRUE;
	gdk_threads_add_idle_full (G_PRIORITY_HIGH_IDLE, room_decide, g_object_ref (part), g_object_unref);
}

static void
show_with_room (GtkWidget *part, GtkWidget *place, int width)
{
	Room *room = g_new0 (Room, 1);

	room->place = place;
	room->room = width;
	g_object_set_data_full (G_OBJECT (part), "room", room, g_free);
	/* shown once the place has its width, so a small window opens small */
	gtk_widget_set_visible (part, FALSE);
	gtk_widget_set_no_show_all (part, TRUE);
	g_signal_connect_object (place, "size-allocate", G_CALLBACK (room_changed), part, 0);
}

/* what can be done with the files */

/* One button of the row: the view's ACTION, with its words where they SAY it. */
static const struct {
	const char *action;
	const char *icon;
	gboolean says;
	gboolean apart;
} TOOLS[] = {
	{ NEMO_ACTION_NEW_FOLDER, "edel-folder-new-symbolic", TRUE, FALSE },
	{ NEMO_ACTION_NEW_EMPTY_DOCUMENT, "edel-document-symbolic", TRUE, FALSE },
	{ NEMO_ACTION_CUT, "edel-cut-symbolic", FALSE, TRUE },
	{ NEMO_ACTION_COPY, "edel-copy-symbolic", FALSE, FALSE },
	{ NEMO_ACTION_PASTE, "edel-paste-symbolic", FALSE, FALSE },
	{ NEMO_ACTION_RENAME, "edel-edit-symbolic", FALSE, FALSE },
	{ NEMO_ACTION_TRASH, "edel-trash-symbolic", FALSE, FALSE },
};

/* Below this the row's buttons are their icons alone. */
#define ROOM_FOR_WORDS 500

static void
tool_clicked (GtkWidget *button, gpointer data)
{
	NemoWindowSlot *slot = NEMO_WINDOW_SLOT (gtk_widget_get_ancestor (button, NEMO_TYPE_WINDOW_SLOT));
	GtkAction *action;

	come_to (button, NEMO_TYPE_WINDOW_SLOT);
	/* what can be done now, and not at the last change of selection */
	if (slot->content_view != NULL) {
		nemo_view_update_menus (slot->content_view);
	}
	action = g_object_get_data (G_OBJECT (button), "action");
	if (action != NULL) {
		gtk_action_activate (action);
	}
}

static void
sort_clicked (GtkWidget *button, gpointer data)
{
	come_to (button, NEMO_TYPE_WINDOW_SLOT);
	menu_below (button, "/SortMenu");
}

static void
tool_name (GtkWidget *button, const char *name, const char *tip)
{
	gtk_widget_set_tooltip_text (button, tip);
	atk_object_set_name (gtk_widget_get_accessible (button), name);
}

static GtkWidget *
tool_new (const char *icon, GCallback clicked)
{
	GtkWidget *button = gtk_button_new ();
	GtkWidget *row = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);

	gtk_container_add (GTK_CONTAINER (row), gtk_image_new_from_icon_name (icon, GTK_ICON_SIZE_MENU));
	gtk_container_add (GTK_CONTAINER (button), row);
	gtk_style_context_add_class (gtk_widget_get_style_context (button), GTK_STYLE_CLASS_FLAT);
	/* a click leaves the keys with the files */
	gtk_widget_set_focus_on_click (button, FALSE);
	g_signal_connect (button, "clicked", clicked, NULL);
	gtk_widget_show_all (button);
	return button;
}

GtkWidget *
nemo_parts_tools_new (void)
{
	GtkWidget *tools = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);
	GtkWidget *sort = tool_new ("edel-sort-symbolic", G_CALLBACK (sort_clicked));
	guint i;

	gtk_style_context_add_class (gtk_widget_get_style_context (tools), "files-tools");
	for (i = 0; i < G_N_ELEMENTS (TOOLS); i++) {
		GtkWidget *button = tool_new (TOOLS[i].icon, G_CALLBACK (tool_clicked));

		if (TOOLS[i].apart) {
			GtkWidget *line = gtk_separator_new (GTK_ORIENTATION_VERTICAL);

			gtk_widget_show (line);
			gtk_box_pack_start (GTK_BOX (tools), line, FALSE, FALSE, 0);
		}
		if (TOOLS[i].says) {
			GtkWidget *words = gtk_label_new (NULL);

			/* it gives way first, so it never holds a window wide */
			gtk_label_set_ellipsize (GTK_LABEL (words), PANGO_ELLIPSIZE_END);
			gtk_container_add (GTK_CONTAINER (gtk_bin_get_child (GTK_BIN (button))), words);
			g_object_set_data (G_OBJECT (button), "words", words);
			show_with_room (words, tools, ROOM_FOR_WORDS);
		}
		gtk_box_pack_start (GTK_BOX (tools), button, FALSE, FALSE, 0);
		g_object_set_data (G_OBJECT (tools), TOOLS[i].action, button);
	}
	tool_name (sort, _("Sort"), _("Sort"));
	gtk_box_pack_end (GTK_BOX (tools), sort, FALSE, FALSE, 0);
	g_object_set_data (G_OBJECT (tools), "sort", sort);
	gtk_widget_show (tools);
	return tools;
}

void
nemo_parts_tools_follow (GtkWidget *tools, GtkActionGroup *actions, gboolean sorts)
{
	guint i;

	/* a view that has just been made has none yet */
	if (actions == NULL) {
		return;
	}
	/* a list is sorted by a click on its columns */
	gtk_widget_set_visible (g_object_get_data (G_OBJECT (tools), "sort"), sorts);
	for (i = 0; i < G_N_ELEMENTS (TOOLS); i++) {
		GtkWidget *button = g_object_get_data (G_OBJECT (tools), TOOLS[i].action);
		GtkWidget *words = g_object_get_data (G_OBJECT (button), "words");
		GtkAction *action = gtk_action_group_get_action (actions, TOOLS[i].action);
		char **parts;
		g_autofree char *name = NULL, *keys = NULL, *tip = NULL;
		GtkAccelKey key;

		if (g_object_get_data (G_OBJECT (button), "action") != action) {
			GBinding *able = g_object_get_data (G_OBJECT (button), "able");

			g_clear_pointer (&able, g_binding_unbind);
			able = g_object_bind_property (action, "sensitive", button, "sensitive", G_BINDING_SYNC_CREATE);
			g_object_set_data (G_OBJECT (button), "able", able);
			g_object_set_data_full (G_OBJECT (button), "action", g_object_ref (action), g_object_unref);
		}
		/* the menus' own words, which mark the letter for the keyboard */
		parts = g_strsplit (gtk_action_get_label (action), "_", 2);
		name = g_strjoinv ("", parts);
		g_strfreev (parts);
		if (gtk_action_get_accel_path (action) != NULL &&
		    gtk_accel_map_lookup_entry (gtk_action_get_accel_path (action), &key) && key.accel_key != 0) {
			keys = gtk_accelerator_get_label (key.accel_key, key.accel_mods);
			tip = g_strdup_printf ("%s (%s)", name, keys);
		}
		tool_name (button, name, tip != NULL ? tip : name);
		if (words != NULL) {
			gtk_label_set_text (GTK_LABEL (words), name);
		}
	}
}

/* the line at the foot of the files */

GtkWidget *
nemo_parts_foot_new (void)
{
	GtkWidget *foot = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);
	GtkWidget *count = label_new ("count");
	GtkWidget *chosen = label_new ("chosen");

	gtk_style_context_add_class (gtk_widget_get_style_context (foot), "files-foot");
	gtk_box_pack_start (GTK_BOX (foot), count, FALSE, FALSE, 0);
	gtk_box_pack_start (GTK_BOX (foot), chosen, TRUE, TRUE, 0);
	gtk_label_set_ellipsize (GTK_LABEL (count), PANGO_ELLIPSIZE_NONE);
	g_object_set_data (G_OBJECT (foot), "count", count);
	g_object_set_data (G_OBJECT (foot), "chosen", chosen);
	gtk_widget_show (foot);
	return foot;
}

void
nemo_parts_foot_set_chosen (GtkWidget *foot, const char *markup)
{
	gtk_label_set_markup (g_object_get_data (G_OBJECT (foot), "chosen"), markup != NULL ? markup : "");
}

void
nemo_parts_foot_set_count (GtkWidget *foot, guint folders, guint files, gboolean known)
{	g_autofree char *of_folders = g_strdup_printf (ngettext ("%'u folder", "%'u folders", folders), folders);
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
	gtk_label_set_text (g_object_get_data (G_OBJECT (foot), "count"), text);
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

GtkWidget *
nemo_parts_window_buttons_new (GtkWidget *toolbar)
{
	GtkWidget *box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 0);

	gtk_container_add (GTK_CONTAINER (box),
			   window_button_new ("edel-tab-new-symbolic", _("New _Tab"), G_CALLBACK (tab_clicked)));
	gtk_container_add (GTK_CONTAINER (box),
			   window_button_new ("edel-window-new-symbolic", _("New _Window"), G_CALLBACK (window_clicked)));
	gtk_style_context_add_class (gtk_widget_get_style_context (box), "pill");
	show_with_room (box, toolbar, ROOM_FOR_WINDOW_BUTTONS);
	return box;
}

/* The toolbar is the open tab's, so it stands under the tabs, and with a
 * single tab above everything, the preview too. A notebook draws
 * its tabs and its page as one, so the toolbar lies over the page, and every
 * page keeps room for it at its top: NemoWindowSlot's toolbar_room. */

static gboolean
place_under_tabs (GtkOverlay *overlay, GtkWidget *toolbar, GdkRectangle *place, gpointer data)
{
	GtkNotebook *tabs = GTK_NOTEBOOK (gtk_bin_get_child (GTK_BIN (overlay)));
	GtkWidget *page = gtk_notebook_get_nth_page (tabs, gtk_notebook_get_current_page (tabs));

	if (page == NULL) {
		return FALSE;
	}
	gtk_widget_get_allocation (NEMO_WINDOW_SLOT (page)->toolbar_room, place);
	return TRUE;
}

static void
tabs_shown_changed (GtkNotebook *tabs, GParamSpec *property, NemoWindowPane *pane)
{
	if (pane->window != NULL) {
		nemo_parts_place_toolbars (pane->window);
	}
}

GtkWidget *
nemo_parts_tabs_new (NemoWindowPane *pane)
{
	GtkWidget *overlay = gtk_overlay_new ();

	g_object_set_data_full (G_OBJECT (pane), "toolbar-room",
				gtk_size_group_new (GTK_SIZE_GROUP_BOTH), g_object_unref);
	gtk_container_add (GTK_CONTAINER (overlay), pane->notebook);
	g_signal_connect (overlay, "get-child-position", G_CALLBACK (place_under_tabs), NULL);
	g_signal_connect_object (pane->notebook, "notify::show-tabs", G_CALLBACK (tabs_shown_changed), pane, 0);
	gtk_widget_show (overlay);
	return overlay;
}

void
nemo_parts_tab_joined (NemoWindowPane *pane, NemoWindowSlot *slot)
{
	GtkSizeGroup *room = g_object_get_data (G_OBJECT (pane), "toolbar-room");
	GtkSizeGroup *old = g_object_get_data (G_OBJECT (slot), "toolbar-room");

	if (old != NULL) {
		gtk_size_group_remove_widget (old, slot->toolbar_room);
	}
	gtk_size_group_add_widget (room, slot->toolbar_room);
	g_object_set_data_full (G_OBJECT (slot), "toolbar-room", g_object_ref (room), g_object_unref);
}

void
nemo_parts_place_toolbars (NemoWindow *window)
{
	GList *panes = window->details->panes;
	gboolean under_tabs = panes != NULL && panes->next == NULL &&
			      gtk_notebook_get_show_tabs (GTK_NOTEBOOK (NEMO_WINDOW_PANE (panes->data)->notebook));
	GList *l;

	for (l = panes; l != NULL; l = l->next) {
		NemoWindowPane *pane = l->data;
		GtkSizeGroup *room = g_object_get_data (G_OBJECT (pane), "toolbar-room");
		GtkWidget *overlay = gtk_widget_get_parent (pane->notebook);
		GtkWidget *here = gtk_widget_get_parent (pane->tool_bar);

		if (here == (under_tabs ? overlay : window->details->toolbar_holder)) {
			continue;
		}
		g_object_ref (pane->tool_bar);
		gtk_container_remove (GTK_CONTAINER (here), pane->tool_bar);
		if (under_tabs) {
			gtk_overlay_add_overlay (GTK_OVERLAY (overlay), pane->tool_bar);
			gtk_size_group_add_widget (room, pane->tool_bar);
		} else {
			gtk_size_group_remove_widget (room, pane->tool_bar);
			gtk_box_pack_start (GTK_BOX (window->details->toolbar_holder), pane->tool_bar, TRUE, TRUE, 0);
		}
		g_object_unref (pane->tool_bar);
	}
}

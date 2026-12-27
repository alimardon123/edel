/* The window that renames several files at once: find and replace, or a name
 * with numbers, and a preview of every new name before anything is renamed.
 * The folders are read in a thread, so a name that is already taken is seen
 * before the rename starts.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-rename-window.h"

#include <string.h>
#include <glib/gi18n.h>

#include <eel/eel-stock-dialogs.h>

#include <libnemo-private/nemo-file.h>
#include <libnemo-private/nemo-file-undo-manager.h>
#include <libnemo-private/nemo-file-undo-operations.h>
#include <libnemo-private/nemo-rename-many.h>

typedef enum {
	COL_NOW,
	COL_NEW,
	COL_WEIGHT,
	N_COLUMNS
} Column;

typedef enum {
	RESPONSE_RENAME = 1
} Response;

typedef struct {
	GFile *location;
	char *name;		/* the real name */
	gboolean folder;
	char *key;		/* sorts by the display name */
} Item;

typedef struct {
	GtkWidget *dialog;
	GtkWidget *content;
	GtkWidget *stack;
	GtkWidget *find_entry;
	GtkWidget *replace_entry;
	GtkWidget *name_entry;
	GtkWidget *start_spin;
	GtkWidget *tree;
	GtkListStore *store;
	GtkWidget *problem_label;
	GtkWidget *rename_button;

	guint count;
	GFile **locations;	/* NULL terminated */
	char **old_names;	/* NULL terminated */
	gboolean *folders;
	GHashTable *taken;	/* folder uri -> set of names; NULL until read */

	gboolean reading;	/* the folders are still being read */
	gboolean renaming;
	gboolean closed;	/* the dialog went away while a task still ran */
	guint tasks;		/* tasks still running that point here */
	GCancellable *cancellable;
	GPtrArray *before;	/* GFile, the files before a rename, for undo */
} RenameWindow;

static void
item_free (gpointer data)
{
	Item *item = data;

	g_object_unref (item->location);
	g_free (item->name);
	g_free (item->key);
	g_free (item);
}

static gint
compare_items (gconstpointer a, gconstpointer b)
{
	const Item *x = *(Item * const *) a;
	const Item *y = *(Item * const *) b;

	return strcmp (x->key, y->key);
}

static void
window_free (RenameWindow *w)
{
	guint i;

	for (i = 0; i < w->count; i++) {
		g_object_unref (w->locations[i]);
		g_free (w->old_names[i]);
	}
	g_free (w->locations);
	g_free (w->old_names);
	g_free (w->folders);
	if (w->taken != NULL) {
		g_hash_table_unref (w->taken);
	}
	if (w->before != NULL) {
		g_ptr_array_unref (w->before);
	}
	g_clear_object (&w->cancellable);
	g_free (w);
}

/* The files as an array for the rename. It holds no references of its own:
 * the rename takes its own. */
static GPtrArray *
locations_array (RenameWindow *w)
{
	GPtrArray *files = g_ptr_array_new ();
	guint i;

	for (i = 0; i < w->count; i++) {
		g_ptr_array_add (files, w->locations[i]);
	}
	return files;
}

/* The names the page now shows, as the rename will use them. */
static char **
wanted_names (RenameWindow *w)
{
	const char *page = gtk_stack_get_visible_child_name (GTK_STACK (w->stack));

	if (g_strcmp0 (page, "replace") == 0) {
		return nemo_rename_many_replace ((const char * const *) w->old_names,
						 gtk_entry_get_text (GTK_ENTRY (w->find_entry)),
						 gtk_entry_get_text (GTK_ENTRY (w->replace_entry)));
	}
	return nemo_rename_many_number ((const char * const *) w->old_names, w->folders,
					gtk_entry_get_text (GTK_ENTRY (w->name_entry)),
					(guint) gtk_spin_button_get_value_as_int (GTK_SPIN_BUTTON (w->start_spin)));
}

static void
set_busy (RenameWindow *w, gboolean busy)
{
	gtk_widget_set_sensitive (w->content, !busy);
	gtk_widget_set_sensitive (gtk_dialog_get_action_area (GTK_DIALOG (w->dialog)), !busy);
}

/* Shows the new names, marks the ones that change, and says what is wrong. */
static void
preview_update (RenameWindow *w)
{
	g_auto (GStrv) names = NULL;
	g_autofree char *problem = NULL;
	GtkTreeSelection *selection;
	gboolean changed = FALSE;
	int at = -1;
	guint i;

	names = wanted_names (w);

	gtk_list_store_clear (w->store);
	for (i = 0; i < w->count; i++) {
		GtkTreeIter iter;
		gboolean differs = strcmp (w->old_names[i], names[i]) != 0;

		if (differs) {
			changed = TRUE;
		}
		gtk_list_store_append (w->store, &iter);
		gtk_list_store_set (w->store, &iter,
				    COL_NOW, w->old_names[i],
				    COL_NEW, names[i],
				    COL_WEIGHT, differs ? PANGO_WEIGHT_BOLD : PANGO_WEIGHT_NORMAL,
				    -1);
	}

	problem = nemo_rename_many_problem ((GFile * const *) w->locations,
					    (const char * const *) w->old_names,
					    (const char * const *) names,
					    w->taken, &at);

	/* a line of space keeps the height when there is nothing to say */
	gtk_label_set_text (GTK_LABEL (w->problem_label), problem != NULL ? problem : " ");
	gtk_widget_set_sensitive (w->rename_button, problem == NULL && changed && !w->reading);

	selection = gtk_tree_view_get_selection (GTK_TREE_VIEW (w->tree));
	if (at >= 0) {
		GtkTreePath *path = gtk_tree_path_new_from_indices (at, -1);

		gtk_tree_selection_select_path (selection, path);
		gtk_tree_view_scroll_to_cell (GTK_TREE_VIEW (w->tree), path, NULL, FALSE, 0, 0);
		gtk_tree_path_free (path);
	} else {
		gtk_tree_selection_unselect_all (selection);
	}
}

static void
preview_changed (GtkWidget *source, gpointer data)
{
	preview_update (data);
}

static void
page_changed (GObject *stack, GParamSpec *pspec, gpointer data)
{
	preview_update (data);
}

static void
rename_done (GObject *source, GAsyncResult *result, gpointer data)
{
	RenameWindow *w = data;
	g_autoptr (GError) error = NULL;
	g_autoptr (GPtrArray) renamed = NULL;
	NemoFileUndoInfo *info;
	GPtrArray *renamed_out = NULL;

	w->renaming = FALSE;

	if (!nemo_rename_many_finish (result, &renamed_out, &error)) {
		/* the error says whether anything was left changed */
		eel_show_error_dialog (_("The items could not be renamed"), error->message, GTK_WINDOW (w->dialog));
		set_busy (w, FALSE);
		preview_update (w);
		return;
	}
	renamed = renamed_out;

	info = nemo_file_undo_info_rename_many_new (w->before, renamed);
	nemo_file_undo_manager_set_action (info);
	g_object_unref (info);

	gtk_widget_destroy (w->dialog);
}

static void
rename_start (RenameWindow *w)
{
	g_autoptr (GPtrArray) files = NULL;
	char **names;

	names = wanted_names (w);
	files = locations_array (w);

	/* the undo step keeps the files as they are now */
	if (w->before != NULL) {
		g_ptr_array_unref (w->before);
	}
	w->before = g_ptr_array_new_with_free_func (g_object_unref);
	{
		guint i;

		for (i = 0; i < w->count; i++) {
			g_ptr_array_add (w->before, g_object_ref (w->locations[i]));
		}
	}

	w->renaming = TRUE;
	set_busy (w, TRUE);
	nemo_rename_many_async (files, names, NULL, rename_done, w);
}

static void
response_cb (GtkDialog *dialog, gint response, gpointer data)
{
	RenameWindow *w = data;

	/* nothing closes or changes while the files are being renamed */
	if (w->renaming) {
		g_signal_stop_emission_by_name (dialog, "response");
		return;
	}

	if (response == RESPONSE_RENAME) {
		rename_start (w);
	} else if (response == GTK_RESPONSE_CANCEL || response == GTK_RESPONSE_DELETE_EVENT) {
		gtk_widget_destroy (GTK_WIDGET (dialog));
	}
}

static void
dialog_destroyed (GtkWidget *dialog, gpointer data)
{
	RenameWindow *w = data;

	w->dialog = NULL;
	g_cancellable_cancel (w->cancellable);
	if (w->tasks == 0) {
		window_free (w);
	} else {
		w->closed = TRUE;
	}
}

/* Reads the names in each folder, in a thread. Returns a hash table from a
 * folder's uri to the set of names in it. */
static void
read_folders_thread (GTask *task, gpointer source, gpointer task_data, GCancellable *cancellable)
{
	GPtrArray *parents = task_data;
	g_autoptr (GHashTable) taken = g_hash_table_new_full (g_str_hash, g_str_equal, g_free,
							      (GDestroyNotify) g_hash_table_unref);
	guint i;

	for (i = 0; i < parents->len; i++) {
		GFile *parent = g_ptr_array_index (parents, i);
		g_autofree char *uri = g_file_get_uri (parent);
		g_autoptr (GHashTable) names = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
		g_autoptr (GFileEnumerator) children = NULL;
		g_autoptr (GError) error = NULL;
		GFileInfo *info;

		children = g_file_enumerate_children (parent, G_FILE_ATTRIBUTE_STANDARD_NAME,
						      G_FILE_QUERY_INFO_NOFOLLOW_SYMLINKS, cancellable, &error);
		if (children == NULL) {
			g_task_return_error (task, g_steal_pointer (&error));
			return;
		}

		while ((info = g_file_enumerator_next_file (children, cancellable, &error)) != NULL) {
			g_hash_table_add (names, g_strdup (g_file_info_get_name (info)));
			g_object_unref (info);
		}
		if (error != NULL) {
			g_task_return_error (task, g_steal_pointer (&error));
			return;
		}

		g_hash_table_insert (taken, g_strdup (uri), g_steal_pointer (&names));
	}

	g_task_return_pointer (task, g_steal_pointer (&taken), (GDestroyNotify) g_hash_table_unref);
}

static void
folders_read (GObject *source, GAsyncResult *result, gpointer data)
{
	RenameWindow *w = data;
	g_autoptr (GError) error = NULL;
	GHashTable *taken;

	w->tasks--;
	if (w->closed) {
		if (w->tasks == 0) {
			window_free (w);
		}
		return;
	}

	taken = g_task_propagate_pointer (G_TASK (result), &error);
	if (taken == NULL) {
		if (!g_error_matches (error, G_IO_ERROR, G_IO_ERROR_CANCELLED)) {
			eel_show_error_dialog (_("The folder could not be read"), error->message,
					       GTK_WINDOW (w->dialog));
		}
		return;
	}

	if (w->taken != NULL) {
		g_hash_table_unref (w->taken);
	}
	w->taken = taken;
	w->reading = FALSE;
	preview_update (w);
}

static void
read_folders (RenameWindow *w, GPtrArray *parents)
{
	GTask *task;

	task = g_task_new (NULL, w->cancellable, folders_read, w);
	g_task_set_source_tag (task, read_folders);
	g_task_set_task_data (task, parents, (GDestroyNotify) g_ptr_array_unref);
	g_task_run_in_thread (task, read_folders_thread);
	g_object_unref (task);
	w->tasks++;
}

/* The page that finds and replaces, and the page that names and numbers. */
static GtkWidget *
find_page (RenameWindow *w)
{
	GtkWidget *grid = gtk_grid_new ();
	GtkWidget *find_label = gtk_label_new_with_mnemonic (_("_Find"));
	GtkWidget *replace_label = gtk_label_new_with_mnemonic (_("_Replace with"));

	gtk_grid_set_row_spacing (GTK_GRID (grid), 8);
	gtk_grid_set_column_spacing (GTK_GRID (grid), 8);

	w->find_entry = gtk_entry_new ();
	w->replace_entry = gtk_entry_new ();
	gtk_label_set_mnemonic_widget (GTK_LABEL (find_label), w->find_entry);
	gtk_label_set_mnemonic_widget (GTK_LABEL (replace_label), w->replace_entry);

	gtk_grid_attach (GTK_GRID (grid), find_label, 0, 0, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), w->find_entry, 1, 0, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), replace_label, 0, 1, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), w->replace_entry, 1, 1, 1, 1);

	gtk_widget_set_hexpand (w->find_entry, TRUE);
	return grid;
}

static GtkWidget *
number_page (RenameWindow *w)
{
	GtkWidget *grid = gtk_grid_new ();
	GtkWidget *name_label = gtk_label_new_with_mnemonic (_("_Name"));
	GtkWidget *start_label = gtk_label_new_with_mnemonic (_("_Start at"));

	gtk_grid_set_row_spacing (GTK_GRID (grid), 8);
	gtk_grid_set_column_spacing (GTK_GRID (grid), 8);

	w->name_entry = gtk_entry_new ();
	w->start_spin = gtk_spin_button_new_with_range (0, 99999, 1);
	gtk_spin_button_set_value (GTK_SPIN_BUTTON (w->start_spin), 1);
	gtk_label_set_mnemonic_widget (GTK_LABEL (name_label), w->name_entry);
	gtk_label_set_mnemonic_widget (GTK_LABEL (start_label), w->start_spin);

	gtk_grid_attach (GTK_GRID (grid), name_label, 0, 0, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), w->name_entry, 1, 0, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), start_label, 0, 1, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), w->start_spin, 1, 1, 1, 1);

	gtk_widget_set_hexpand (w->name_entry, TRUE);
	return grid;
}

static void
add_name_column (GtkWidget *tree, const char *title, Column column)
{
	GtkTreeViewColumn *col = gtk_tree_view_column_new ();
	GtkCellRenderer *renderer = gtk_cell_renderer_text_new ();

	gtk_tree_view_column_set_title (col, title);
	gtk_tree_view_column_set_expand (col, TRUE);
	gtk_tree_view_column_set_resizable (col, TRUE);

	g_object_set (renderer, "ellipsize", PANGO_ELLIPSIZE_MIDDLE, "ellipsize-set", TRUE, NULL);
	gtk_tree_view_column_pack_start (col, renderer, TRUE);
	gtk_tree_view_column_add_attribute (col, renderer, "text", column);
	if (column == COL_NEW) {
		gtk_tree_view_column_add_attribute (col, renderer, "weight", COL_WEIGHT);
	}
	gtk_tree_view_append_column (GTK_TREE_VIEW (tree), col);
}

static void
build_ui (RenameWindow *w, GtkWindow *parent)
{
	GtkWidget *dialog;
	GtkWidget *vbox;
	GtkWidget *switcher;
	GtkWidget *scrolled;
	g_autofree char *title = g_strdup_printf (ngettext ("Rename %d item", "Rename %d items", w->count), w->count);

	dialog = g_object_new (GTK_TYPE_DIALOG,
			       "use-header-bar", 0,
			       "modal", TRUE,
			       "transient-for", parent,
			       "title", title,
			       NULL);
	w->dialog = dialog;
	gtk_style_context_add_class (gtk_widget_get_style_context (dialog), "nemo-rename-window");

	vbox = gtk_box_new (GTK_ORIENTATION_VERTICAL, 12);
	gtk_container_set_border_width (GTK_CONTAINER (vbox), 18);
	w->content = vbox;

	/* the two ways to make the names, one above the other */
	w->stack = gtk_stack_new ();
	gtk_stack_set_transition_type (GTK_STACK (w->stack), GTK_STACK_TRANSITION_TYPE_NONE);
	gtk_stack_add_titled (GTK_STACK (w->stack), find_page (w), "replace", _("Find and replace"));
	gtk_stack_add_titled (GTK_STACK (w->stack), number_page (w), "number", _("Name and number"));

	switcher = gtk_stack_switcher_new ();
	gtk_stack_switcher_set_stack (GTK_STACK_SWITCHER (switcher), GTK_STACK (w->stack));
	gtk_widget_set_halign (switcher, GTK_ALIGN_CENTER);
	gtk_box_pack_start (GTK_BOX (vbox), switcher, FALSE, FALSE, 0);
	gtk_box_pack_start (GTK_BOX (vbox), w->stack, FALSE, FALSE, 0);

	/* the preview of every name */
	w->store = gtk_list_store_new (N_COLUMNS, G_TYPE_STRING, G_TYPE_STRING, G_TYPE_INT);
	w->tree = gtk_tree_view_new_with_model (GTK_TREE_MODEL (w->store));
	g_object_unref (w->store);
	add_name_column (w->tree, _("Now"), COL_NOW);
	add_name_column (w->tree, _("New name"), COL_NEW);

	scrolled = gtk_scrolled_window_new (NULL, NULL);
	gtk_scrolled_window_set_min_content_width (GTK_SCROLLED_WINDOW (scrolled), 460);
	gtk_scrolled_window_set_min_content_height (GTK_SCROLLED_WINDOW (scrolled), 240);
	gtk_scrolled_window_set_shadow_type (GTK_SCROLLED_WINDOW (scrolled), GTK_SHADOW_IN);
	gtk_container_add (GTK_CONTAINER (scrolled), w->tree);
	gtk_widget_set_vexpand (scrolled, TRUE);
	gtk_box_pack_start (GTK_BOX (vbox), scrolled, TRUE, TRUE, 0);

	w->problem_label = gtk_label_new (" ");
	gtk_label_set_xalign (GTK_LABEL (w->problem_label), 0);
	gtk_label_set_line_wrap (GTK_LABEL (w->problem_label), TRUE);
	gtk_style_context_add_class (gtk_widget_get_style_context (w->problem_label), "dim-label");
	gtk_box_pack_start (GTK_BOX (vbox), w->problem_label, FALSE, FALSE, 0);

	gtk_box_pack_start (GTK_BOX (gtk_dialog_get_content_area (GTK_DIALOG (dialog))), vbox, TRUE, TRUE, 0);

	gtk_dialog_add_button (GTK_DIALOG (dialog), _("_Cancel"), GTK_RESPONSE_CANCEL);
	w->rename_button = gtk_dialog_add_button (GTK_DIALOG (dialog), _("_Rename"), RESPONSE_RENAME);
	gtk_style_context_add_class (gtk_widget_get_style_context (w->rename_button), "suggested-action");
	gtk_widget_set_sensitive (w->rename_button, FALSE);
	gtk_dialog_set_default_response (GTK_DIALOG (dialog), RESPONSE_RENAME);

	/* Enter in any entry does the default action */
	gtk_entry_set_activates_default (GTK_ENTRY (w->find_entry), TRUE);
	gtk_entry_set_activates_default (GTK_ENTRY (w->replace_entry), TRUE);
	gtk_entry_set_activates_default (GTK_ENTRY (w->name_entry), TRUE);
	gtk_entry_set_activates_default (GTK_ENTRY (w->start_spin), TRUE);

	g_signal_connect (w->find_entry, "changed", G_CALLBACK (preview_changed), w);
	g_signal_connect (w->replace_entry, "changed", G_CALLBACK (preview_changed), w);
	g_signal_connect (w->name_entry, "changed", G_CALLBACK (preview_changed), w);
	g_signal_connect (w->start_spin, "value-changed", G_CALLBACK (preview_changed), w);
	g_signal_connect (w->stack, "notify::visible-child-name", G_CALLBACK (page_changed), w);
	g_signal_connect (dialog, "response", G_CALLBACK (response_cb), w);
	g_signal_connect (dialog, "destroy", G_CALLBACK (dialog_destroyed), w);
}

void
nemo_rename_window_show (GtkWindow *parent, GList *files)
{
	RenameWindow *w;
	GPtrArray *items = g_ptr_array_new_with_free_func (item_free);
	GPtrArray *parents = g_ptr_array_new_with_free_func (g_object_unref);
	GList *walk;
	guint i;

	for (walk = files; walk != NULL; walk = walk->next) {
		NemoFile *file = walk->data;
		g_autofree char *display = nemo_file_get_display_name (file);
		Item *item = g_new0 (Item, 1);

		item->location = nemo_file_get_location (file);
		item->name = nemo_file_get_name (file);
		item->folder = nemo_file_is_directory (file);
		item->key = g_utf8_collate_key_for_filename (display, -1);
		g_ptr_array_add (items, item);
	}
	g_ptr_array_sort (items, compare_items);

	w = g_new0 (RenameWindow, 1);
	w->count = items->len;
	w->locations = g_new0 (GFile *, w->count + 1);
	w->old_names = g_new0 (char *, w->count + 1);
	w->folders = g_new0 (gboolean, w->count + 1);
	w->cancellable = g_cancellable_new ();
	w->reading = TRUE;

	for (i = 0; i < w->count; i++) {
		Item *item = g_ptr_array_index (items, i);
		g_autoptr (GFile) parent_folder = g_file_get_parent (item->location);

		/* each folder is read once */
		if (parent_folder != NULL) {
			guint j;
			gboolean seen = FALSE;

			for (j = 0; j < parents->len; j++) {
				if (g_file_equal (g_ptr_array_index (parents, j), parent_folder)) {
					seen = TRUE;
					break;
				}
			}
			if (!seen) {
				g_ptr_array_add (parents, g_object_ref (parent_folder));
			}
		}

		w->locations[i] = g_object_ref (item->location);
		w->old_names[i] = g_strdup (item->name);
		w->folders[i] = item->folder;
	}
	g_ptr_array_unref (items);

	build_ui (w, parent);
	preview_update (w);
	read_folders (w, parents);

	gtk_widget_show_all (w->dialog);
	gtk_widget_grab_focus (w->find_entry);
}

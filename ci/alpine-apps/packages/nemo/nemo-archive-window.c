/* The windows of the archive actions. They ask the person, run the work from
 * libnemo-private/nemo-archive.c in a worker thread, so it shows in Files'
 * own progress window with Cancel, and tell the person what was made or what
 * went wrong.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-archive-window.h"

#include <string.h>
#include <glib/gi18n.h>
#include <gtk/gtk.h>

#include <eel/eel-stock-dialogs.h>
#include <libnemo-private/nemo-archive.h>
#include <libnemo-private/nemo-file.h>
#include <libnemo-private/nemo-file-changes-queue.h>
#include <libnemo-private/nemo-progress-info.h>

#include "nemo-application.h"
#include "nemo-window-pane.h"
#include "nemo-window-private.h"
#include "nemo-window-slot.h"

/* What the person asked for, in the order of the Kind list in the dialog. */
static const NemoArchiveKind compress_kinds[] = {
	NEMO_ARCHIVE_ZIP,
	NEMO_ARCHIVE_TAR_XZ,
	NEMO_ARCHIVE_7Z
};

/* Extract: a job */

typedef struct {
	GFile *archive;   /* owned */
	GFile *folder;    /* owned: where its contents go */
} ExtractItem;

typedef struct {
	GtkWindow *parent;          /* owned: the window the questions come from */
	GList *items;               /* ExtractItem, one per archive */
	NemoProgressInfo *progress; /* owned */
	GCancellable *cancellable;  /* owned: the progress window's Cancel */
	GList *made;                /* GFile, owned: what was made */
	GError *error;              /* owned: the first failure */
	char *failed_name;          /* owned: the archive that failed */
} ExtractJob;

/* A question to the person, asked on the main thread for the worker. */
typedef struct {
	const char *name;
	gboolean again;
	GtkWindow *parent;
	char *password;      /* the answer, NULL when the person gave up */
	gboolean done;
	GMutex lock;
	GCond cond;
} PasswordAsk;

/* PARENT, or NULL when the person has closed it since the job began. */
static GtkWindow *
still_there (GtkWindow *parent)
{
	return parent != NULL && gtk_widget_get_visible (GTK_WIDGET (parent)) ? parent : NULL;
}

static gboolean
ask_password_main (gpointer data)
{
	PasswordAsk *ask = data;
	GtkWidget *dialog, *content, *row, *label, *entry;
	g_autofree char *text = NULL;
	gint response;

	dialog = g_object_new (GTK_TYPE_DIALOG,
			       "title", _("Password needed"),
			       "transient-for", still_there (ask->parent),
			       "modal", TRUE,
			       "use-header-bar", 0,
			       NULL);
	gtk_dialog_add_buttons (GTK_DIALOG (dialog),
				_("_Cancel"), GTK_RESPONSE_CANCEL,
				_("_Extract"), GTK_RESPONSE_OK,
				NULL);
	gtk_dialog_set_default_response (GTK_DIALOG (dialog), GTK_RESPONSE_OK);

	content = gtk_dialog_get_content_area (GTK_DIALOG (dialog));
	gtk_container_set_border_width (GTK_CONTAINER (content), 18);
	gtk_box_set_spacing (GTK_BOX (content), 12);

	if (ask->again) {
		text = g_strdup (_("That password did not open it. Try again."));
	} else {
		text = g_strdup_printf (_("\"%s\" is locked. Type its password."), ask->name);
	}
	label = gtk_label_new (text);
	gtk_label_set_xalign (GTK_LABEL (label), 0);
	gtk_label_set_line_wrap (GTK_LABEL (label), TRUE);
	gtk_box_pack_start (GTK_BOX (content), label, FALSE, FALSE, 0);

	row = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 8);
	label = gtk_label_new_with_mnemonic (_("_Password"));
	entry = gtk_entry_new ();
	gtk_entry_set_visibility (GTK_ENTRY (entry), FALSE);
	gtk_entry_set_activates_default (GTK_ENTRY (entry), TRUE);
	gtk_widget_set_hexpand (entry, TRUE);
	gtk_label_set_mnemonic_widget (GTK_LABEL (label), entry);
	gtk_box_pack_start (GTK_BOX (row), label, FALSE, FALSE, 0);
	gtk_box_pack_start (GTK_BOX (row), entry, TRUE, TRUE, 0);
	gtk_box_pack_start (GTK_BOX (content), row, FALSE, FALSE, 0);

	gtk_widget_show_all (dialog);
	gtk_widget_grab_focus (entry);
	response = gtk_dialog_run (GTK_DIALOG (dialog));

	g_mutex_lock (&ask->lock);
	if (response == GTK_RESPONSE_OK) {
		ask->password = g_strdup (gtk_entry_get_text (GTK_ENTRY (entry)));
	}
	ask->done = TRUE;
	g_cond_signal (&ask->cond);
	g_mutex_unlock (&ask->lock);

	gtk_widget_destroy (dialog);
	return G_SOURCE_REMOVE;
}

/* Called in the worker thread: waits until the person has answered. */
static char *
ask_password (const char *name, gboolean again, gpointer data)
{
	ExtractJob *job = data;
	PasswordAsk ask = { name, again, job->parent, NULL, FALSE, { 0 }, { 0 } };

	/* the progress window does not come up over the question */
	nemo_progress_info_pause (job->progress);
	g_mutex_init (&ask.lock);
	g_cond_init (&ask.cond);

	g_main_context_invoke (NULL, ask_password_main, &ask);

	g_mutex_lock (&ask.lock);
	while (!ask.done) {
		g_cond_wait (&ask.cond, &ask.lock);
	}
	g_mutex_unlock (&ask.lock);

	g_mutex_clear (&ask.lock);
	g_cond_clear (&ask.cond);
	nemo_progress_info_resume (job->progress);
	return ask.password;
}

static void
extract_progress (guint64 done, guint64 whole, gpointer data)
{
	ExtractJob *job = data;

	nemo_progress_info_set_progress (job->progress, done, whole);
}

static void
extract_thread (GTask *task, gpointer source, gpointer data, GCancellable *cancellable)
{
	ExtractJob *job = data;
	NemoArchiveCalls calls = { extract_progress, ask_password, job };
	GList *l;

	(void) source;
	nemo_progress_info_start (job->progress);

	for (l = job->items; l != NULL; l = l->next) {
		ExtractItem *item = l->data;
		g_autofree char *name = g_file_get_basename (item->archive);
		g_autofree char *status = g_strdup_printf (_("Extracting \"%s\""), name);
		g_autoptr (GError) error = NULL;
		GFile *made;

		nemo_progress_info_set_status (job->progress, status);
		made = nemo_archive_extract (item->archive, item->folder, &calls, cancellable, &error);
		if (made == NULL) {
			job->error = g_steal_pointer (&error);
			job->failed_name = g_strdup (name);
			break;
		}
		job->made = g_list_prepend (job->made, made);
	}
	job->made = g_list_reverse (job->made);

	if (job->error != NULL) {
		g_task_return_error (task, g_steal_pointer (&job->error));
	} else {
		g_task_return_boolean (task, TRUE);
	}
}

static void
extract_job_free (ExtractJob *job)
{
	GList *l;

	for (l = job->items; l != NULL; l = l->next) {
		ExtractItem *item = l->data;

		g_object_unref (item->archive);
		g_object_unref (item->folder);
		g_free (item);
	}
	g_list_free (job->items);
	g_list_free_full (job->made, g_object_unref);
	g_clear_error (&job->error);
	g_free (job->failed_name);
	g_clear_object (&job->progress);
	g_clear_object (&job->cancellable);
	g_clear_object (&job->parent);
	g_free (job);
}

static void
extract_finished (GObject *source, GAsyncResult *result, gpointer data)
{
	ExtractJob *job = data;
	g_autoptr (GError) error = NULL;
	GList *l;

	(void) source;
	g_task_propagate_boolean (G_TASK (result), &error);

	for (l = job->made; l != NULL; l = l->next) {
		nemo_file_changes_queue_file_added (l->data);
	}
	nemo_file_changes_consume_changes (TRUE);

	if (error != NULL && !g_error_matches (error, G_IO_ERROR, G_IO_ERROR_CANCELLED)) {
		g_autofree char *title = g_strdup_printf (_("\"%s\" could not be extracted"), job->failed_name);

		eel_show_error_dialog (title, error->message, still_there (job->parent));
	}

	nemo_progress_info_finish (job->progress);
	extract_job_free (job);
}

/* Asks which folder to extract into. Returns it, or NULL when the person
 * gave up. */
static GFile *
ask_folder (GtkWindow *parent)
{
	GtkFileChooserNative *chooser;
	GFile *folder = NULL;

	chooser = gtk_file_chooser_native_new (_("Extract to"), parent,
					       GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER,
					       _("_Extract"), _("_Cancel"));
	if (gtk_native_dialog_run (GTK_NATIVE_DIALOG (chooser)) == GTK_RESPONSE_ACCEPT) {
		folder = gtk_file_chooser_get_file (GTK_FILE_CHOOSER (chooser));
	}
	g_object_unref (chooser);
	return folder;
}

void
nemo_archive_extract_here (GtkWindow *parent, GList *files, gboolean ask_where)
{
	ExtractJob *job;
	GFile *folder = NULL;
	GList *l;

	if (ask_where) {
		folder = ask_folder (parent);
		if (folder == NULL) {
			return;
		}
	}

	job = g_new0 (ExtractJob, 1);
	job->parent = parent != NULL ? g_object_ref (parent) : NULL;
	for (l = files; l != NULL; l = l->next) {
		ExtractItem *item = g_new0 (ExtractItem, 1);

		item->archive = nemo_file_get_location (NEMO_FILE (l->data));
		if (folder != NULL) {
			item->folder = g_object_ref (folder);
		} else {
			item->folder = nemo_file_get_parent_location (NEMO_FILE (l->data));
		}
		if (item->folder == NULL) {
			g_object_unref (item->archive);
			g_free (item);
			continue;
		}
		job->items = g_list_append (job->items, item);
	}
	g_clear_object (&folder);

	if (job->items == NULL) {
		extract_job_free (job);
		return;
	}

	job->progress = nemo_progress_info_new ();
	job->cancellable = nemo_progress_info_get_cancellable (job->progress);
	nemo_progress_info_queue (job->progress);

	{
		GTask *task = g_task_new (NULL, job->cancellable, extract_finished, job);

		g_task_set_task_data (task, job, NULL);
		g_task_run_in_thread (task, extract_thread);
		g_object_unref (task);
	}
}

/* Leaving an archive that was looked into */

/* Whether a tab of any window shows something in ROOT, or is about to. */
static gboolean
shown_somewhere (GFile *root)
{
	GList *w, *p, *l;

	for (w = gtk_application_get_windows (GTK_APPLICATION (nemo_application_get_singleton ())); w != NULL; w = w->next) {
		if (!NEMO_IS_WINDOW (w->data)) {
			continue;
		}
		for (p = NEMO_WINDOW (w->data)->details->panes; p != NULL; p = p->next) {
			for (l = NEMO_WINDOW_PANE (p->data)->slots; l != NULL; l = l->next) {
				NemoWindowSlot *slot = l->data;
				GFile *at[] = { slot->location, slot->pending_location };
				guint i;

				for (i = 0; i < G_N_ELEMENTS (at); i++) {
					if (at[i] != NULL && (g_file_equal (at[i], root) || g_file_has_prefix (at[i], root))) {
						return TRUE;
					}
				}
			}
		}
	}
	return FALSE;
}

/* An archive that was left, on its way to being closed. The app stays for
 * this even when its last window has closed. */
typedef struct {
	GFile *root;
	int tries;
} Left;

static gboolean left_try (gpointer data);

static void
left_free (Left *left)
{
	g_object_unref (left->root);
	g_free (left);
	g_application_release (G_APPLICATION (nemo_application_get_singleton ()));
}

static void
left_done (GObject *mount, GAsyncResult *result, gpointer data)
{
	Left *left = data;
	g_autoptr (GError) error = NULL;

	/* what Files itself was still reading of it takes a moment to end; one
	 * that another app reads a file of stays until the person logs out */
	if (!g_mount_unmount_with_operation_finish (G_MOUNT (mount), result, &error) &&
	    g_error_matches (error, G_IO_ERROR, G_IO_ERROR_BUSY) && ++left->tries < 5) {
		g_timeout_add_seconds (left->tries, left_try, left);
		return;
	}
	left_free (left);
}

static void
left_found (GObject *root, GAsyncResult *result, gpointer data)
{
	Left *left = data;
	g_autoptr (GMount) mount = g_file_find_enclosing_mount_finish (G_FILE (root), result, NULL);

	if (mount == NULL || shown_somewhere (left->root)) {
		left_free (left);
		return;
	}
	g_mount_unmount_with_operation (mount, G_MOUNT_UNMOUNT_NONE, NULL, NULL, left_done, left);
}

static gboolean
left_try (gpointer data)
{
	Left *left = data;

	g_file_find_enclosing_mount_async (left->root, G_PRIORITY_DEFAULT, NULL, left_found, left);
	return G_SOURCE_REMOVE;
}

void
nemo_archive_left (GFile *location)
{
	g_autoptr (GFile) root = NULL;
	Left *left;

	if (location == NULL || !g_file_has_uri_scheme (location, "archive")) {
		return;
	}
	root = g_file_resolve_relative_path (location, "/");
	if (shown_somewhere (root)) {
		return;
	}
	left = g_new0 (Left, 1);
	left->root = g_steal_pointer (&root);
	g_application_hold (G_APPLICATION (nemo_application_get_singleton ()));
	left_try (left);
}

/* Compress: a job */

typedef struct {
	GtkWindow *parent;          /* owned */
	GList *files;               /* GFile, owned */
	GFile *folder;              /* owned */
	char *name;                 /* owned, without the extension */
	NemoArchiveKind kind;
	char *password;             /* owned, NULL for none */
	NemoProgressInfo *progress; /* owned */
	GCancellable *cancellable;  /* owned */
	GFile *made;                /* owned */
} CompressJob;

static void
compress_progress (guint64 done, guint64 whole, gpointer data)
{
	CompressJob *job = data;

	nemo_progress_info_set_progress (job->progress, done, whole);
}

static void
compress_thread (GTask *task, gpointer source, gpointer data, GCancellable *cancellable)
{
	CompressJob *job = data;
	NemoArchiveCalls calls = { compress_progress, NULL, job };
	g_autoptr (GError) error = NULL;

	(void) source;
	nemo_progress_info_start (job->progress);
	job->made = nemo_archive_compress (job->files, job->folder, job->name, job->kind,
					   job->password, &calls, cancellable, &error);
	if (job->made == NULL) {
		g_task_return_error (task, g_steal_pointer (&error));
	} else {
		g_task_return_boolean (task, TRUE);
	}
}

static void
compress_job_free (CompressJob *job)
{
	g_list_free_full (job->files, g_object_unref);
	g_clear_object (&job->folder);
	g_clear_object (&job->made);
	g_free (job->name);
	g_free (job->password);
	g_clear_object (&job->progress);
	g_clear_object (&job->cancellable);
	g_clear_object (&job->parent);
	g_free (job);
}

static void
compress_finished (GObject *source, GAsyncResult *result, gpointer data)
{
	CompressJob *job = data;
	g_autoptr (GError) error = NULL;

	(void) source;
	g_task_propagate_boolean (G_TASK (result), &error);

	if (job->made != NULL) {
		nemo_file_changes_queue_file_added (job->made);
	}
	nemo_file_changes_consume_changes (TRUE);

	if (error != NULL && !g_error_matches (error, G_IO_ERROR, G_IO_ERROR_CANCELLED)) {
		eel_show_error_dialog (_("The items could not be compressed"), error->message, still_there (job->parent));
	}

	nemo_progress_info_finish (job->progress);
	compress_job_free (job);
}

static void
start_compress (CompressJob *job)
{
	GTask *task;
	gint count = g_list_length (job->files);

	job->progress = nemo_progress_info_new ();
	job->cancellable = nemo_progress_info_get_cancellable (job->progress);
	nemo_progress_info_take_status (job->progress,
					g_strdup_printf (ngettext ("Compressing %d item", "Compressing %d items", count),
							 count));
	nemo_progress_info_queue (job->progress);

	task = g_task_new (NULL, job->cancellable, compress_finished, job);
	g_task_set_task_data (task, job, NULL);
	g_task_run_in_thread (task, compress_thread);
	g_object_unref (task);
}

/* The compress dialog */

typedef struct {
	GtkWidget *dialog;
	GtkWidget *ok;
	GtkWidget *name;
	GtkWidget *kind;
	GtkWidget *password_label;
	GtkWidget *password;
	GtkWidget *description;
} CompressDialog;

static int
kind_index (CompressDialog *cd)
{
	int index = gtk_combo_box_get_active (GTK_COMBO_BOX (cd->kind));

	return index < 0 ? 0 : index;
}

/* A name is usable when it is not empty, "." or "..", and has no slash. */
static gboolean
name_usable (const char *name)
{
	return name[0] != '\0' && strcmp (name, ".") != 0 && strcmp (name, "..") != 0 &&
	       strchr (name, '/') == NULL;
}

static void
update_name (CompressDialog *cd)
{
	gtk_dialog_set_response_sensitive (GTK_DIALOG (cd->dialog), GTK_RESPONSE_OK,
					   name_usable (gtk_entry_get_text (GTK_ENTRY (cd->name))));
}

static void
update_kind (CompressDialog *cd)
{
	NemoArchiveKind kind = compress_kinds[kind_index (cd)];
	gboolean zip = kind == NEMO_ARCHIVE_ZIP;
	const char *words;

	gtk_widget_set_visible (cd->password_label, zip);
	gtk_widget_set_visible (cd->password, zip);

	switch (kind) {
	case NEMO_ARCHIVE_ZIP:
		if (gtk_entry_get_text_length (GTK_ENTRY (cd->password)) > 0) {
			words = _("Opens with the password only. Windows needs 7-Zip or WinRAR for it.");
		} else {
			words = _("Opens on every computer.");
		}
		break;
	case NEMO_ARCHIVE_TAR_XZ:
		words = _("Smaller, for Linux and Mac.");
		break;
	case NEMO_ARCHIVE_7Z:
	default:
		words = _("Smallest. Windows and Mac need an app for it on older versions.");
		break;
	}
	gtk_label_set_text (GTK_LABEL (cd->description), words);
}

static void
on_kind_changed (GtkComboBox *combo, gpointer data)
{
	(void) combo;
	update_kind (data);
}

static void
on_name_changed (GtkEditable *editable, gpointer data)
{
	(void) editable;
	update_name (data);
}

static void
on_password_changed (GtkEditable *editable, gpointer data)
{
	(void) editable;
	update_kind (data);
}

static void
on_reveal (GtkEntry *entry, GtkEntryIconPosition position, GdkEvent *event, gpointer data)
{
	(void) position;
	(void) event;
	(void) data;
	gtk_entry_set_visibility (entry, !gtk_entry_get_visibility (entry));
}

/* The name the dialog starts with: the item's name without its extension for
 * one file, the folder's name for several items. */
static char *
default_name (GList *files)
{
	NemoFile *first = files->data;
	g_autofree char *display = NULL;
	const char *dot;

	if (files->next == NULL) {
		display = nemo_file_get_display_name (first);
		dot = strrchr (display, '.');
		if (nemo_file_is_directory (first) || dot == NULL || dot == display) {
			return g_strdup (display);
		}
		return g_strndup (display, dot - display);
	} else {
		g_autoptr (GFile) parent = nemo_file_get_parent_location (first);
		g_autofree char *base = parent != NULL ? g_file_get_basename (parent) : NULL;

		return g_strdup (base != NULL ? base : _("Archive"));
	}
}

static GtkWidget *
build_compress_dialog (CompressDialog *cd, GtkWindow *parent, GList *files)
{
	GtkWidget *content, *grid, *label, *combo;
	g_autofree char *name = NULL;

	cd->dialog = g_object_new (GTK_TYPE_DIALOG,
				   "title", _("Compress"),
				   "transient-for", parent,
				   "modal", TRUE,
				   "use-header-bar", 0,
				   NULL);
	gtk_style_context_add_class (gtk_widget_get_style_context (cd->dialog), "nemo-compress-window");
	gtk_dialog_add_button (GTK_DIALOG (cd->dialog), _("_Cancel"), GTK_RESPONSE_CANCEL);
	cd->ok = gtk_dialog_add_button (GTK_DIALOG (cd->dialog), _("_Compress"), GTK_RESPONSE_OK);
	gtk_style_context_add_class (gtk_widget_get_style_context (cd->ok), "suggested-action");
	gtk_dialog_set_default_response (GTK_DIALOG (cd->dialog), GTK_RESPONSE_OK);

	content = gtk_dialog_get_content_area (GTK_DIALOG (cd->dialog));
	gtk_container_set_border_width (GTK_CONTAINER (content), 18);
	gtk_box_set_spacing (GTK_BOX (content), 12);

	grid = gtk_grid_new ();
	gtk_grid_set_row_spacing (GTK_GRID (grid), 8);
	gtk_grid_set_column_spacing (GTK_GRID (grid), 8);
	gtk_box_pack_start (GTK_BOX (content), grid, FALSE, FALSE, 0);

	/* Name, and the kind of archive beside it */
	name = default_name (files);
	label = gtk_label_new_with_mnemonic (_("_Name"));
	gtk_label_set_xalign (GTK_LABEL (label), 0);
	cd->name = gtk_entry_new ();
	gtk_entry_set_text (GTK_ENTRY (cd->name), name);
	gtk_entry_set_activates_default (GTK_ENTRY (cd->name), TRUE);
	gtk_widget_set_hexpand (cd->name, TRUE);
	gtk_label_set_mnemonic_widget (GTK_LABEL (label), cd->name);
	gtk_grid_attach (GTK_GRID (grid), label, 0, 0, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), cd->name, 1, 0, 1, 1);

	cd->kind = combo = gtk_combo_box_text_new ();
	gtk_combo_box_text_append_text (GTK_COMBO_BOX_TEXT (combo), ".zip");
	gtk_combo_box_text_append_text (GTK_COMBO_BOX_TEXT (combo), ".tar.xz");
	gtk_combo_box_text_append_text (GTK_COMBO_BOX_TEXT (combo), ".7z");
	gtk_combo_box_set_active (GTK_COMBO_BOX (combo), 0);
	atk_object_set_name (gtk_widget_get_accessible (combo), _("Archive type"));
	gtk_grid_attach (GTK_GRID (grid), combo, 2, 0, 1, 1);

	/* Password, for zip only */
	cd->password_label = label = gtk_label_new_with_mnemonic (_("_Password"));
	gtk_label_set_xalign (GTK_LABEL (label), 0);
	cd->password = gtk_entry_new ();
	gtk_entry_set_visibility (GTK_ENTRY (cd->password), FALSE);
	gtk_entry_set_placeholder_text (GTK_ENTRY (cd->password), _("None"));
	gtk_entry_set_activates_default (GTK_ENTRY (cd->password), TRUE);
	gtk_widget_set_hexpand (cd->password, TRUE);
	gtk_label_set_mnemonic_widget (GTK_LABEL (label), cd->password);
	gtk_grid_attach (GTK_GRID (grid), label, 0, 1, 1, 1);
	gtk_grid_attach (GTK_GRID (grid), cd->password, 1, 1, 2, 1);
	if (gtk_icon_theme_has_icon (gtk_icon_theme_get_default (), "xsi-view-reveal-symbolic")) {
		gtk_entry_set_icon_from_icon_name (GTK_ENTRY (cd->password), GTK_ENTRY_ICON_SECONDARY,
						   "xsi-view-reveal-symbolic");
		gtk_entry_set_icon_tooltip_text (GTK_ENTRY (cd->password), GTK_ENTRY_ICON_SECONDARY,
						 _("Show or hide the password"));
		g_signal_connect (cd->password, "icon-press", G_CALLBACK (on_reveal), NULL);
	}

	/* What the kind chosen means */
	cd->description = label = gtk_label_new (NULL);
	gtk_style_context_add_class (gtk_widget_get_style_context (label), "dim-label");
	gtk_label_set_xalign (GTK_LABEL (label), 0);
	gtk_label_set_line_wrap (GTK_LABEL (label), TRUE);
	gtk_grid_attach (GTK_GRID (grid), label, 0, 2, 3, 1);

	g_signal_connect (cd->name, "changed", G_CALLBACK (on_name_changed), cd);
	g_signal_connect (cd->password, "changed", G_CALLBACK (on_password_changed), cd);
	g_signal_connect (combo, "changed", G_CALLBACK (on_kind_changed), cd);

	gtk_widget_show_all (cd->dialog);
	update_kind (cd);
	update_name (cd);
	gtk_editable_select_region (GTK_EDITABLE (cd->name), 0, -1);
	gtk_widget_grab_focus (cd->name);
	return cd->dialog;
}

void
nemo_archive_compress_ask (GtkWindow *parent, GList *files)
{
	CompressDialog cd = { NULL, };
	CompressJob *job;
	GList *l;
	gint response;

	if (files == NULL) {
		return;
	}

	build_compress_dialog (&cd, parent, files);
	response = gtk_dialog_run (GTK_DIALOG (cd.dialog));

	if (response == GTK_RESPONSE_OK && name_usable (gtk_entry_get_text (GTK_ENTRY (cd.name)))) {
		NemoFile *first = files->data;

		job = g_new0 (CompressJob, 1);
		job->parent = parent != NULL ? g_object_ref (parent) : NULL;
		job->name = g_strdup (gtk_entry_get_text (GTK_ENTRY (cd.name)));
		job->kind = compress_kinds[kind_index (&cd)];
		if (job->kind == NEMO_ARCHIVE_ZIP && gtk_entry_get_text_length (GTK_ENTRY (cd.password)) > 0) {
			job->password = g_strdup (gtk_entry_get_text (GTK_ENTRY (cd.password)));
		}
		job->folder = nemo_file_get_parent_location (first);
		for (l = files; l != NULL; l = l->next) {
			job->files = g_list_append (job->files, nemo_file_get_location (NEMO_FILE (l->data)));
		}

		if (job->folder == NULL) {
			compress_job_free (job);
		} else {
			start_compress (job);
		}
	}

	gtk_widget_destroy (cd.dialog);
}

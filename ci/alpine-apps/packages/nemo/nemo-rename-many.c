/* Renaming many files at once: the new names, what is wrong with them, and
 * the renames themselves, all or nothing, done in a thread.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-rename-many.h"

#include <string.h>
#include <glib/gi18n.h>

#include <eel/eel-vfs-extensions.h>
#include <libxapp/xapp-favorites.h>

#include "nemo-file-changes-queue.h"

/* a longest name on the usual disks, in bytes */
#define NAME_MAX_BYTES 255
/* where a file goes while its name is in the way of another one */
#define TEMP_PREFIX ".edel-rename-"

static char *
replace_in (const char *name, const char *find, const char *replace)
{
	GString *out = g_string_new (NULL);
	const char *rest = name;
	const char *hit;

	while ((hit = strstr (rest, find)) != NULL) {
		g_string_append_len (out, rest, hit - rest);
		g_string_append (out, replace);
		rest = hit + strlen (find);
	}
	g_string_append (out, rest);
	return g_string_free (out, FALSE);
}

char **
nemo_rename_many_replace (const char * const *names, const char *find, const char *replace)
{
	GPtrArray *out = g_ptr_array_new ();
	guint i;

	for (i = 0; names[i] != NULL; i++) {
		if (find == NULL || *find == '\0') {
			g_ptr_array_add (out, g_strdup (names[i]));
		} else {
			g_ptr_array_add (out, replace_in (names[i], find, replace != NULL ? replace : ""));
		}
	}
	g_ptr_array_add (out, NULL);
	return (char **) g_ptr_array_free (out, FALSE);
}

/* The extension of NAME as a pointer into it, or NULL. eel's helper starts
 * looking after the first letter, so "a.tar.gz" would keep only ".gz"; a
 * letter in front fixes that. Dot files have no extension and are asked
 * as they are. */
static const char *
extension_of (const char *name)
{
	g_autofree char *padded = NULL;
	char *offset;

	if (*name == '.') {
		return eel_filename_get_extension_offset (name);
	}

	padded = g_strconcat ("x", name, NULL);
	offset = eel_filename_get_extension_offset (padded);
	return offset == NULL ? NULL : name + (offset - padded - 1);
}

char **
nemo_rename_many_number (const char * const *names, const gboolean *folders, const char *name, guint first)
{
	GPtrArray *out = g_ptr_array_new ();
	guint count = 0;
	guint64 biggest;
	guint64 rest;
	int digits = 1;
	guint i;

	while (names[count] != NULL) {
		count++;
	}

	/* the biggest number decides how many digits every number gets */
	biggest = count > 0 ? (guint64) first + count - 1 : first;
	for (rest = biggest; rest >= 10; rest /= 10) {
		digits++;
	}

	for (i = 0; i < count; i++) {
		g_autofree char *number = g_strdup_printf ("%0*" G_GUINT64_FORMAT, digits, (guint64) first + i);
		const char *ext = "";
		const char *offset = NULL;

		/* a folder keeps no extension, so "dir.d" stays one name */
		if (!folders[i]) {
			offset = extension_of (names[i]);
			if (offset != NULL) {
				ext = offset;
			}
		}

		if (name != NULL && *name != '\0') {
			g_ptr_array_add (out, g_strdup_printf ("%s %s%s", name, number, ext));
		} else {
			g_ptr_array_add (out, g_strconcat (number, ext, NULL));
		}
	}
	g_ptr_array_add (out, NULL);
	return (char **) g_ptr_array_free (out, FALSE);
}

/* The folder a file is in, as a uri, so names can be compared per folder. */
static char *
folder_key (GFile *file)
{
	g_autoptr (GFile) parent = g_file_get_parent (file);

	return parent != NULL ? g_file_get_uri (parent) : g_strdup ("");
}

/* The set of names in FOLDER, made in SETS when it is not there yet. */
static GHashTable *
set_in (GHashTable *sets, const char *folder)
{
	GHashTable *set = g_hash_table_lookup (sets, folder);

	if (set == NULL) {
		set = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
		g_hash_table_insert (sets, g_strdup (folder), set);
	}
	return set;
}

/* A folder and something in it, chosen together in a list with open folders:
 * the second would be gone from where it was. Looks once at each folder and
 * the ones above it, so a thousand files of one folder cost one look. */
static char *
one_in_another (GFile * const *files, char **folders, guint count, int *bad)
{
	g_autoptr (GHashTable) chosen = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
	g_autoptr (GHashTable) looked = g_hash_table_new (g_str_hash, g_str_equal);
	guint i;

	for (i = 0; i < count; i++) {
		g_hash_table_add (chosen, g_file_get_uri (files[i]));
	}
	for (i = 0; i < count; i++) {
		g_autoptr (GFile) above = NULL;

		if (!g_hash_table_add (looked, folders[i])) {
			continue;
		}
		above = g_file_get_parent (files[i]);
		while (above != NULL) {
			g_autofree char *uri = g_file_get_uri (above);
			GFile *next;

			if (g_hash_table_contains (chosen, uri)) {
				*bad = i;
				return g_strdup (_("A folder and an item in it cannot be renamed together. Choose one of them."));
			}
			next = g_file_get_parent (above);
			g_object_unref (above);
			above = next;
		}
	}
	return NULL;
}

char *
nemo_rename_many_problem (GFile * const *files, const char * const *names, const char * const *new_names, GHashTable *taken, int *at)
{
	g_autoptr (GHashTable) seen = NULL;
	g_autoptr (GHashTable) away = NULL;
	g_auto (GStrv) folders = NULL;
	guint count;
	guint i;
	char *problem = NULL;
	int bad = -1;

	count = g_strv_length ((char **) new_names);
	folders = g_new0 (char *, count + 1);
	for (i = 0; i < count; i++) {
		folders[i] = folder_key (files[i]);
	}

	problem = one_in_another (files, folders, count, &bad);

	/* the names that files being renamed give up, per folder */
	away = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, (GDestroyNotify) g_hash_table_unref);
	for (i = 0; i < count; i++) {
		if (strcmp (names[i], new_names[i]) != 0) {
			g_hash_table_add (set_in (away, folders[i]), g_strdup (names[i]));
		}
	}

	seen = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, (GDestroyNotify) g_hash_table_unref);
	for (i = 0; i < count && problem == NULL; i++) {
		const char *new_name = new_names[i];
		GHashTable *in_folder;
		GHashTable *gone;

		if (*new_name == '\0') {
			problem = g_strdup (_("Type a name for every item."));
		} else if (strcmp (new_name, ".") == 0 || strcmp (new_name, "..") == 0) {
			problem = g_strdup_printf (_("\"%s\" is not a name a file can have. Choose another name."), new_name);
		} else if (strchr (new_name, '/') != NULL) {
			problem = g_strdup_printf (_("\"%s\" contains a \"/\", which a name cannot hold. Remove it."), new_name);
		} else if (strlen (new_name) > NAME_MAX_BYTES) {
			problem = g_strdup (_("A name is longer than 255 bytes. Make it shorter."));
		} else if (g_hash_table_contains (set_in (seen, folders[i]), new_name)) {
			problem = g_strdup_printf (_("Two items in this folder would both be called \"%s\". Change one of them."), new_name);
		} else {
			g_hash_table_add (set_in (seen, folders[i]), g_strdup (new_name));

			/* a name another file here has is fine only when that file gives it up */
			in_folder = taken != NULL ? g_hash_table_lookup (taken, folders[i]) : NULL;
			gone = g_hash_table_lookup (away, folders[i]);
			if (strcmp (names[i], new_name) != 0 &&
			    in_folder != NULL && g_hash_table_contains (in_folder, new_name) &&
			    !(gone != NULL && g_hash_table_contains (gone, new_name))) {
				problem = g_strdup_printf (_("\"%s\" is already in this folder. Choose another name."), new_name);
			}
		}

		if (problem != NULL) {
			bad = i;
		}
	}

	if (at != NULL) {
		*at = bad;
	}
	return problem;
}

/* The state of one rename, kept by the thread that does it. */
typedef struct {
	GPtrArray *files;	/* GFile, where each file was first */
	GPtrArray *now;		/* GFile, where each file is now */
	char **names;		/* the wanted names, one per file */
	gboolean *changed;	/* whether a file's name changes */
} RenameJob;

/* One rename done, so it can be taken back. */
typedef struct {
	char *old_name;		/* the name the file had before it */
	GFile *to;		/* where it is now */
} Step;

typedef struct {
	RenameJob *job;
	GCancellable *cancellable;
	char **current;		/* each file's name now */
	char **folders;		/* each file's folder, as a uri */
	gboolean *done;		/* whether a file has its wanted name */
	GHashTable *held;	/* folder and name -> index + 1 of the file holding it */
	GPtrArray *steps;	/* Step, in the order they were made */
} State;

static void
step_free (gpointer data)
{
	Step *step = data;

	g_free (step->old_name);
	g_object_unref (step->to);
	g_free (step);
}

static void
rename_job_free (gpointer data)
{
	RenameJob *job = data;

	g_ptr_array_unref (job->files);
	g_ptr_array_unref (job->now);
	g_strfreev (job->names);
	g_free (job->changed);
	g_free (job);
}

static char *
held_key (State *s, guint i, const char *name)
{
	return g_strconcat (s->folders[i], "\n", name, NULL);
}

/* Renames FROM to NAME in its folder. An existing file is never overwritten:
 * the rename fails with G_IO_ERROR_EXISTS. Returns where the file is now, or
 * NULL with ERROR set. */
static GFile *
move_file (GFile *from, const char *name, GCancellable *cancellable, GError **error)
{
	g_autoptr (GFile) parent = g_file_get_parent (from);
	g_autoptr (GFile) target = NULL;

	if (parent == NULL || name == NULL || *name == '\0' ||
	    strcmp (name, ".") == 0 || strcmp (name, "..") == 0 || strchr (name, '/') != NULL) {
		g_set_error (error, G_IO_ERROR, G_IO_ERROR_INVALID_FILENAME,
			     _("\"%s\" is not a name a file can have. Choose another name."), name != NULL ? name : "");
		return NULL;
	}

	/* a server may overwrite without a word, so look first */
	target = g_file_get_child (parent, name);
	if (g_file_query_file_type (target, G_FILE_QUERY_INFO_NOFOLLOW_SYMLINKS, cancellable) != G_FILE_TYPE_UNKNOWN) {
		g_set_error (error, G_IO_ERROR, G_IO_ERROR_EXISTS,
			     _("The name \"%s\" is already taken. Choose another name."), name);
		return NULL;
	}

	return g_file_set_display_name (from, name, cancellable, error);
}

static char *
temp_name (void)
{
	char letters[9];
	guint i;

	for (i = 0; i < 8; i++) {
		letters[i] = (char) g_random_int_range ('a', 'z' + 1);
	}
	letters[8] = '\0';
	return g_strconcat (TEMP_PREFIX, letters, NULL);
}

/* Moves file I to NAME, and records it so it can be taken back. */
static gboolean
move_in_state (State *s, guint i, const char *name, GError **error)
{
	GFile *from = s->job->now->pdata[i];
	GFile *to;
	Step *step;
	char *old_key;

	to = move_file (from, name, s->cancellable, error);
	if (to == NULL) {
		return FALSE;
	}

	step = g_new (Step, 1);
	step->old_name = g_strdup (s->current[i]);
	step->to = g_object_ref (to);
	g_ptr_array_add (s->steps, step);

	g_object_unref (from);
	s->job->now->pdata[i] = to;

	old_key = held_key (s, i, s->current[i]);
	g_hash_table_remove (s->held, old_key);
	g_free (old_key);
	g_hash_table_insert (s->held, held_key (s, i, name), GUINT_TO_POINTER (i + 1));

	g_free (s->current[i]);
	s->current[i] = g_strdup (name);
	return TRUE;
}

/* Gives file I its wanted NAME. On a disk that ignores case, "a" to "A" finds
 * the file itself, so such a file goes by a temporary name first. */
static gboolean
rename_in_state (State *s, guint i, const char *name, GError **error)
{
	g_autofree char *old_fold = g_utf8_casefold (s->current[i], -1);
	g_autofree char *new_fold = g_utf8_casefold (name, -1);

	if (strcmp (old_fold, new_fold) == 0 && strcmp (s->current[i], name) != 0) {
		g_autofree char *temp = temp_name ();

		if (!move_in_state (s, i, temp, error)) {
			return FALSE;
		}
	}
	return move_in_state (s, i, name, error);
}

/* Takes the renames back, last first. Returns how many could not be taken
 * back. Going on after a failure leaves the others as far as they can go. */
static guint
take_back (State *s)
{
	guint failed = 0;
	guint j;

	for (j = s->steps->len; j-- > 0;) {
		Step *step = g_ptr_array_index (s->steps, j);
		g_autoptr (GFile) back = move_file (step->to, step->old_name, NULL, NULL);

		if (back == NULL) {
			failed++;
		}
	}
	return failed;
}

static char *
with_full_stop (const char *text)
{
	gsize len = strlen (text);

	if (len > 0 && text[len - 1] == '.') {
		return g_strdup (text);
	}
	return g_strconcat (text, ".", NULL);
}

/* Renames every file that must change, so that a name is free before a file
 * takes it. Returns FALSE with ERROR set after putting every rename back. */
static gboolean
rename_all (RenameJob *job, GCancellable *cancellable, GError **error)
{
	State s;
	guint n = job->files->len;
	guint i;
	guint left = 0;
	gboolean ok = TRUE;
	guint failing = 0;
	g_autoptr (GError) local = NULL;

	if (g_strv_length (job->names) != n) {
		g_set_error (error, G_IO_ERROR, G_IO_ERROR_INVALID_ARGUMENT,
			     _("The new names do not match the items. Nothing was changed."));
		return FALSE;
	}

	s.job = job;
	s.cancellable = cancellable;
	s.current = g_new0 (char *, n + 1);
	s.folders = g_new0 (char *, n + 1);
	s.done = g_new0 (gboolean, n + 1);
	s.held = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
	s.steps = g_ptr_array_new_with_free_func (step_free);

	for (i = 0; i < n; i++) {
		g_autofree char *base = g_file_get_basename (job->files->pdata[i]);

		s.current[i] = g_strdup (base != NULL ? base : "");
		s.folders[i] = folder_key (job->files->pdata[i]);
		job->changed[i] = strcmp (s.current[i], job->names[i]) != 0;
		g_hash_table_insert (s.held, held_key (&s, i, s.current[i]), GUINT_TO_POINTER (i + 1));
		if (job->changed[i]) {
			left++;
		}
	}

	while (ok && left > 0) {
		gboolean progress = FALSE;

		for (i = 0; ok && i < n; i++) {
			g_autofree char *want = NULL;
			gpointer holder;

			if (!job->changed[i] || s.done[i]) {
				continue;
			}

			want = held_key (&s, i, job->names[i]);
			holder = g_hash_table_lookup (s.held, want);
			if (holder != NULL) {
				guint h = GPOINTER_TO_UINT (holder) - 1;

				/* a file still to move is waited for; anything else keeps its name */
				if (job->changed[h] && !s.done[h]) {
					continue;
				}
				g_set_error (&local, G_IO_ERROR, G_IO_ERROR_EXISTS,
					     _("The name \"%s\" is already taken. Choose another name."), job->names[i]);
				ok = FALSE;
				failing = i;
				break;
			}

			if (!rename_in_state (&s, i, job->names[i], &local)) {
				ok = FALSE;
				failing = i;
				break;
			}
			s.done[i] = TRUE;
			left--;
			progress = TRUE;
		}

		/* nothing could move: the files wait for each other in a ring, so
		 * move one of them out of the way to a temporary name */
		if (ok && !progress && left > 0) {
			for (i = 0; i < n; i++) {
				if (job->changed[i] && !s.done[i]) {
					break;
				}
			}
			{
				g_autofree char *temp = temp_name ();

				if (!move_in_state (&s, i, temp, &local)) {
					ok = FALSE;
					failing = i;
				}
			}
		}
	}

	if (!ok) {
		g_autofree char *what = g_file_get_basename (job->files->pdata[failing]);
		g_autofree char *sentence = with_full_stop (local->message);
		guint failed = take_back (&s);

		g_set_error (error, local->domain, local->code,
			     _("Could not rename \"%s\". %s%s"), what, sentence,
			     failed == 0 ? _(" Nothing was changed.") : _(" Some items could not be put back. Check their names."));
	}

	for (i = 0; i < n; i++) {
		g_free (s.current[i]);
		g_free (s.folders[i]);
	}
	g_free (s.current);
	g_free (s.folders);
	g_free (s.done);
	g_hash_table_unref (s.held);
	g_ptr_array_unref (s.steps);
	return ok;
}

static void
rename_thread (GTask *task, gpointer source, gpointer task_data, GCancellable *cancellable)
{
	g_autoptr (GError) error = NULL;

	if (!rename_all (task_data, cancellable, &error)) {
		g_task_return_error (task, g_steal_pointer (&error));
		return;
	}
	g_task_return_boolean (task, TRUE);
}

void
nemo_rename_many_async (GPtrArray *files, char **new_names, GCancellable *cancellable, GAsyncReadyCallback callback, gpointer user_data)
{
	GTask *task;
	RenameJob *job;
	guint i;

	job = g_new0 (RenameJob, 1);
	job->files = g_ptr_array_new_with_free_func (g_object_unref);
	job->now = g_ptr_array_new_with_free_func (g_object_unref);
	for (i = 0; i < files->len; i++) {
		g_ptr_array_add (job->files, g_object_ref (files->pdata[i]));
		g_ptr_array_add (job->now, g_object_ref (files->pdata[i]));
	}
	job->names = new_names;
	job->changed = g_new0 (gboolean, files->len + 1);

	task = g_task_new (NULL, cancellable, callback, user_data);
	g_task_set_source_tag (task, nemo_rename_many_async);
	g_task_set_task_data (task, job, rename_job_free);
	g_task_run_in_thread (task, rename_thread);
	g_object_unref (task);
}

gboolean
nemo_rename_many_finish (GAsyncResult *result, GPtrArray **renamed, GError **error)
{
	GTask *task = G_TASK (result);
	RenameJob *job = g_task_get_task_data (task);
	guint i;

	if (!g_task_propagate_boolean (task, error)) {
		return FALSE;
	}

	for (i = 0; i < job->files->len; i++) {
		if (job->changed[i]) {
			g_autofree char *old_uri = g_file_get_uri (job->files->pdata[i]);
			g_autofree char *new_uri = g_file_get_uri (job->now->pdata[i]);

			nemo_file_changes_queue_file_moved (job->files->pdata[i], job->now->pdata[i]);
			/* a favourite follows its file, as it does for one rename */
			xapp_favorites_rename (xapp_favorites_get_default (), old_uri, new_uri);
		}
	}
	nemo_file_changes_consume_changes (TRUE);

	if (renamed != NULL) {
		*renamed = g_ptr_array_ref (job->now);
	}
	return TRUE;
}

/* Compressing and extracting archives for the Files app. Everything here
 * blocks, so it runs in a worker thread; src/nemo-archive-window.c asks the
 * person and shows the results.
 *
 * Work is written into a hidden folder or file next to the result and moved
 * into place only when it is whole, so a failed or cancelled job leaves
 * nothing behind, and nothing that exists is ever overwritten.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>
#include "nemo-archive.h"

#include <string.h>
#include <glib/gi18n.h>
#include <gio/gio.h>
#include <gnome-autoar/gnome-autoar.h>

/* How many names to try before giving up on a free one. */
#define NUMBER_TRIES 1000
/* How often autoar reports progress, in microseconds. */
#define NOTIFY_INTERVAL 100000

/* The archives that hold a tree of files. */
static const char *const folder_mimes[] = {
	"application/zip",
	"application/x-7z-compressed",
	"application/vnd.rar",
	"application/x-rar",
	"application/x-rar-compressed",
	"application/x-tar",
	"application/x-compressed-tar",
	"application/x-bzip-compressed-tar",
	"application/x-bzip2-compressed-tar",
	"application/x-xz-compressed-tar",
	"application/x-lzma-compressed-tar",
	"application/x-zstd-compressed-tar",
	"application/x-cpio",
	"application/x-lha",
	NULL
};

/* A single file packed with one of these. */
static const char *const file_mimes[] = {
	"application/gzip",
	"application/x-gzip",
	"application/x-bzip",
	"application/x-bzip2",
	"application/x-xz",
	"application/zstd",
	"application/x-zstd",
	NULL
};

static gboolean
mime_in (const char *mime_type, const char *const *list)
{
	int i;

	if (mime_type == NULL) {
		return FALSE;
	}
	for (i = 0; list[i] != NULL; i++) {
		if (strcmp (mime_type, list[i]) == 0) {
			return TRUE;
		}
	}
	return FALSE;
}

gboolean
nemo_archive_is (const char *mime_type)
{
	return mime_in (mime_type, folder_mimes) || mime_in (mime_type, file_mimes);
}

gboolean
nemo_archive_has_folders (const char *mime_type)
{
	return mime_in (mime_type, folder_mimes);
}

const char *
nemo_archive_extension (NemoArchiveKind kind)
{
	switch (kind) {
	case NEMO_ARCHIVE_TAR_XZ:
		return ".tar.xz";
	case NEMO_ARCHIVE_7Z:
		return ".7z";
	case NEMO_ARCHIVE_ZIP:
	default:
		return ".zip";
	}
}

GFile *
nemo_archive_inside (GFile *archive)
{
	const char * const *schemes = g_vfs_get_supported_uri_schemes (g_vfs_get_default ());
	g_autofree char *uri = NULL, *once = NULL, *twice = NULL, *inside = NULL;

	if (schemes == NULL || !g_strv_contains (schemes, "archive") ||
	    g_file_has_uri_scheme (archive, "archive")) {
		return NULL;
	}
	/* GVfs takes the archive's address, escaped, for the host's name, which
	 * is escaped once more in an address of its own */
	uri = g_file_get_uri (archive);
	once = g_uri_escape_string (uri, NULL, FALSE);
	twice = g_uri_escape_string (once, NULL, FALSE);
	inside = g_strdup_printf ("archive://%s/", twice);
	return g_file_new_for_uri (inside);
}

GFile *
nemo_archive_of (GFile *location)
{
	g_autofree char *uri = NULL, *host = NULL, *once = NULL, *archive = NULL;
	const char *start, *end;

	if (!g_file_has_uri_scheme (location, "archive")) {
		return NULL;
	}
	uri = g_file_get_uri (location);
	start = uri + strlen ("archive://");
	end = strchr (start, '/');
	if (end != NULL && end[1] != '\0') {
		return NULL;
	}
	host = end != NULL ? g_strndup (start, end - start) : g_strdup (start);
	once = g_uri_unescape_string (host, NULL);
	archive = once != NULL ? g_uri_unescape_string (once, NULL) : NULL;
	return archive != NULL ? g_file_new_for_uri (archive) : NULL;
}

GFile *
nemo_archive_outside (GFile *location)
{
	g_autoptr (GFile) archive = nemo_archive_of (location);

	return archive != NULL ? g_file_get_parent (archive) : NULL;
}

/* The name an archive's contents go under: "photos" for "photos.zip" and for
 * "photos.tar.xz". Returns a new string. */
static char *
archive_stem (const char *name)
{
	const char *dot = strrchr (name, '.');
	char *stem;
	size_t length;

	if (dot == NULL || dot == name) {
		return g_strdup (name);
	}
	stem = g_strndup (name, dot - name);
	length = strlen (stem);
	if (length > 4 && g_ascii_strcasecmp (stem + length - 4, ".tar") == 0) {
		stem[length - 4] = '\0';
	}
	return stem;
}

/* Splits NAME into the part before its extension and the extension, which
 * is empty for a folder or a name with no dot. Both are new strings. */
static void
split_name (const char *name, gboolean is_file, char **stem, char **ext)
{
	const char *dot = is_file ? strrchr (name, '.') : NULL;

	if (dot == NULL || dot == name) {
		*stem = g_strdup (name);
		*ext = g_strdup ("");
	} else {
		*stem = g_strndup (name, dot - name);
		*ext = g_strdup (dot);
	}
}

static void
random_letters (char *out)
{
	int i;

	for (i = 0; i < 6; i++) {
		out[i] = 'a' + g_random_int_range (0, 26);
	}
	out[6] = '\0';
}

/* Removes FILE, and for a folder all in it. It never follows a link: a link
 * is removed, not what it points to. Only ever called on what this file made.
 * Problems are logged, because nothing can be shown to the person here. */
static void
discard (GFile *file)
{
	g_autoptr (GError) error = NULL;
	g_autoptr (GFileInfo) info = NULL;
	g_autoptr (GFileEnumerator) children = NULL;
	GFileInfo *child_info;

	info = g_file_query_info (file, G_FILE_ATTRIBUTE_STANDARD_TYPE,
				  G_FILE_QUERY_INFO_NOFOLLOW_SYMLINKS, NULL, &error);
	if (info == NULL) {
		if (!g_error_matches (error, G_IO_ERROR, G_IO_ERROR_NOT_FOUND)) {
			g_warning ("Could not look at \"%s\": %s", g_file_peek_path (file), error->message);
		}
		return;
	}

	if (g_file_info_get_file_type (info) == G_FILE_TYPE_DIRECTORY) {
		children = g_file_enumerate_children (file, G_FILE_ATTRIBUTE_STANDARD_NAME,
						      G_FILE_QUERY_INFO_NOFOLLOW_SYMLINKS, NULL, &error);
		while (children != NULL && (child_info = g_file_enumerator_next_file (children, NULL, &error)) != NULL) {
			g_autoptr (GFileInfo) owned = child_info;
			g_autoptr (GFile) child = g_file_get_child (file, g_file_info_get_name (owned));

			discard (child);
		}
		if (error != NULL) {
			g_warning ("Could not list \"%s\": %s", g_file_peek_path (file), error->message);
			g_clear_error (&error);
		}
	}

	if (!g_file_delete (file, NULL, &error) && !g_error_matches (error, G_IO_ERROR, G_IO_ERROR_NOT_FOUND)) {
		g_warning ("Could not remove \"%s\": %s", g_file_peek_path (file), error->message);
	}
}

/* Moves SRC into FOLDER as STEM + EXT, or as "STEM 2 EXT" and so on when that
 * name is taken. Never overwrites. Returns the new file, or NULL with ERROR. */
static GFile *
move_numbered (GFile *src, GFile *folder, const char *stem, const char *ext, GError **error)
{
	int n;

	for (n = 1; n <= NUMBER_TRIES; n++) {
		g_autofree char *name = NULL;
		g_autoptr (GFile) dest = NULL;
		g_autoptr (GError) local = NULL;

		if (n == 1) {
			name = g_strconcat (stem, ext, NULL);
		} else {
			name = g_strdup_printf ("%s %d%s", stem, n, ext);
		}
		dest = g_file_get_child (folder, name);
		if (g_file_move (src, dest, G_FILE_COPY_NO_FALLBACK_FOR_MOVE | G_FILE_COPY_NOFOLLOW_SYMLINKS,
				 NULL, NULL, NULL, &local)) {
			return g_object_ref (dest);
		}
		if (!g_error_matches (local, G_IO_ERROR, G_IO_ERROR_EXISTS)) {
			g_propagate_error (error, g_steal_pointer (&local));
			return NULL;
		}
	}
	g_set_error (error, G_IO_ERROR, G_IO_ERROR_EXISTS,
		     _("Could not find a free name for \"%s\". Move or rename the item in the way, then try again."),
		     stem);
	return NULL;
}

/* Makes a new hidden folder in FOLDER named "." STEM "." WHAT "-" six letters.
 * Returns it, or NULL with ERROR. */
static GFile *
make_hidden_folder (GFile *folder, const char *stem, const char *what, GError **error)
{
	int n;

	for (n = 0; n < NUMBER_TRIES; n++) {
		char letters[7];
		g_autofree char *name = NULL;
		g_autoptr (GFile) dir = NULL;
		g_autoptr (GError) local = NULL;

		random_letters (letters);
		name = g_strdup_printf (".%s.%s-%s", stem, what, letters);
		dir = g_file_get_child (folder, name);
		if (g_file_make_directory (dir, NULL, &local)) {
			return g_object_ref (dir);
		}
		if (!g_error_matches (local, G_IO_ERROR, G_IO_ERROR_EXISTS)) {
			g_propagate_error (error, g_steal_pointer (&local));
			return NULL;
		}
	}
	g_set_error (error, G_IO_ERROR, G_IO_ERROR_EXISTS,
		     _("Could not find a free name for \"%s\". Move or rename the item in the way, then try again."),
		     stem);
	return NULL;
}

/* Makes a name for the part file of a compression that nothing has. */
static GFile *
make_part_file (GFile *folder, const char *name, const char *ext, GError **error)
{
	int n;

	for (n = 0; n < NUMBER_TRIES; n++) {
		char letters[7];
		g_autofree char *part = NULL;
		g_autoptr (GFile) file = NULL;

		random_letters (letters);
		part = g_strdup_printf (".%s.part-%s%s", name, letters, ext);
		file = g_file_get_child (folder, part);
		if (!g_file_query_exists (file, NULL)) {
			return g_object_ref (file);
		}
	}
	g_set_error (error, G_IO_ERROR, G_IO_ERROR_EXISTS,
		     _("Could not find a free name for \"%s\". Move or rename the item in the way, then try again."),
		     name);
	return NULL;
}

/* Turns what autoar reported into the words a person can act on. */
static void
set_extract_error (GError *from, GError **to)
{
	g_autofree char *lower = g_utf8_strdown (from->message, -1);

	if (g_error_matches (from, AUTOAR_EXTRACTOR_ERROR, AUTOAR_NOT_AN_ARCHIVE_ERRNO) ||
	    strstr (lower, "damaged") != NULL ||
	    strstr (lower, "truncated") != NULL ||
	    strstr (lower, "corrupt") != NULL ||
	    strstr (lower, "unrecognized") != NULL ||
	    strstr (lower, "not an archive") != NULL) {
		g_set_error_literal (to, G_IO_ERROR, G_IO_ERROR_INVALID_DATA,
				     _("The file is damaged or is not an archive that can be opened here."));
	} else {
		g_set_error_literal (to, from->domain, from->code, from->message);
	}
}

/* What one try at an archive has seen: the password, the errors, the end. */
typedef struct {
	const NemoArchiveCalls *calls;
	GCancellable *cancellable;
	const char *name;
	gboolean again;      /* the last password did not open it */
	char *password;      /* this try's password, owned */
	gboolean asked;      /* the archive asked for one in this try */
	gboolean gave_up;
	gboolean completed;
	gboolean empty;
	GError *error;       /* the first error, owned */
} ExtractRun;

static void
extract_run_clear (ExtractRun *run)
{
	g_clear_pointer (&run->password, g_free);
	g_clear_error (&run->error);
	run->asked = FALSE;
	run->gave_up = FALSE;
	run->completed = FALSE;
	run->empty = FALSE;
}

static void
extract_progress (AutoarExtractor *extractor, guint64 done, guint files, gpointer data)
{
	ExtractRun *run = data;

	(void) files;
	if (run->calls != NULL && run->calls->progress != NULL) {
		run->calls->progress (done, autoar_extractor_get_total_size (extractor), run->calls->data);
	}
}

static void
extract_error (AutoarExtractor *extractor, GError *error, gpointer data)
{
	ExtractRun *run = data;

	(void) extractor;
	/* An empty archive is not a failure: it becomes an empty folder. */
	if (g_error_matches (error, AUTOAR_EXTRACTOR_ERROR, AUTOAR_EMPTY_ARCHIVE_ERRNO)) {
		run->empty = TRUE;
	} else if (run->error == NULL) {
		run->error = g_error_copy (error);
	}
}

static void
extract_completed (AutoarExtractor *extractor, gpointer data)
{
	ExtractRun *run = data;

	(void) extractor;
	run->completed = TRUE;
}

/* autoar asks for the password when it needs one; the same one is used for
 * the rest of this try. */
static char *
extract_passphrase (AutoarExtractor *extractor, gpointer data)
{
	ExtractRun *run = data;

	(void) extractor;
	if (run->password == NULL && !run->gave_up &&
	    run->calls != NULL && run->calls->password != NULL) {
		run->asked = TRUE;
		run->password = run->calls->password (run->name, run->again, run->calls->data);
		if (run->password == NULL) {
			run->gave_up = TRUE;
		}
	}
	return run->password != NULL ? g_strdup (run->password) : NULL;
}

/* One try: extracts ARCHIVE into the hidden folder HIDDEN. */
static gboolean
extract_once (GFile *archive, GFile *hidden, ExtractRun *run, GError **error)
{
	g_autoptr (AutoarExtractor) extractor = autoar_extractor_new (archive, hidden);

	autoar_extractor_set_output_is_dest (extractor, TRUE);
	autoar_extractor_set_notify_interval (extractor, NOTIFY_INTERVAL);
	g_signal_connect (extractor, "progress", G_CALLBACK (extract_progress), run);
	g_signal_connect (extractor, "error", G_CALLBACK (extract_error), run);
	g_signal_connect (extractor, "completed", G_CALLBACK (extract_completed), run);
	g_signal_connect (extractor, "request-passphrase", G_CALLBACK (extract_passphrase), run);

	autoar_extractor_start (extractor, run->cancellable);

	if (g_cancellable_set_error_if_cancelled (run->cancellable, error)) {
		return FALSE;
	}
	if (run->error != NULL) {
		set_extract_error (run->error, error);
		return FALSE;
	}
	if (!run->completed && !run->empty) {
		g_set_error_literal (error, G_IO_ERROR, G_IO_ERROR_INVALID_DATA,
				     _("The file is damaged or is not an archive that can be opened here."));
		return FALSE;
	}
	return TRUE;
}

/* Moves what is in HIDDEN to where it belongs in FOLDER: one thing at the top
 * goes out under its own name, several things, or none, become the folder
 * STEM. HIDDEN is then gone, or empty and for the caller to discard. */
static GFile *
place_extracted (GFile *hidden, GFile *folder, const char *stem, GError **error)
{
	g_autoptr (GFileEnumerator) children = NULL;
	g_autoptr (GError) local = NULL;
	GList *infos = NULL;
	GList *l;
	GFile *made = NULL;
	GFileInfo *info;

	children = g_file_enumerate_children (hidden, G_FILE_ATTRIBUTE_STANDARD_NAME "," G_FILE_ATTRIBUTE_STANDARD_TYPE,
					      G_FILE_QUERY_INFO_NOFOLLOW_SYMLINKS, NULL, &local);
	if (children == NULL) {
		g_propagate_error (error, g_steal_pointer (&local));
		return NULL;
	}
	while ((info = g_file_enumerator_next_file (children, NULL, &local)) != NULL) {
		infos = g_list_prepend (infos, info);
	}
	if (local != NULL) {
		g_list_free_full (infos, g_object_unref);
		g_propagate_error (error, g_steal_pointer (&local));
		return NULL;
	}

	if (infos != NULL && infos->next == NULL) {
		GFileInfo *only = infos->data;
		gboolean is_file = g_file_info_get_file_type (only) != G_FILE_TYPE_DIRECTORY;
		g_autofree char *child_stem = NULL;
		g_autofree char *child_ext = NULL;
		g_autoptr (GFile) src = g_file_get_child (hidden, g_file_info_get_name (only));

		split_name (g_file_info_get_name (only), is_file, &child_stem, &child_ext);
		made = move_numbered (src, folder, child_stem, child_ext, error);
		if (made != NULL) {
			/* the hidden folder is empty now */
			discard (hidden);
		}
	} else {
		made = move_numbered (hidden, folder, stem, "", error);
	}

	for (l = infos; l != NULL; l = l->next) {
		g_object_unref (l->data);
	}
	g_list_free (infos);
	return made;
}

GFile *
nemo_archive_extract (GFile *archive, GFile *folder, const NemoArchiveCalls *calls,
		      GCancellable *cancellable, GError **error)
{
	g_autofree char *base = g_file_get_basename (archive);
	g_autofree char *stem = archive_stem (base);
	ExtractRun run = { NULL, };
	gboolean again = FALSE;

	if (calls == NULL) {
		static const NemoArchiveCalls none = { NULL, NULL, NULL };

		calls = &none;
	}

	for (;;) {
		g_autoptr (GFile) hidden = NULL;
		g_autoptr (GError) local = NULL;
		GFile *made;
		gboolean wrong;

		hidden = make_hidden_folder (folder, stem, "extracting", error);
		if (hidden == NULL) {
			return NULL;
		}

		extract_run_clear (&run);
		run.calls = calls;
		run.cancellable = cancellable;
		run.name = base;
		run.again = again;

		if (extract_once (archive, hidden, &run, &local)) {
			made = place_extracted (hidden, folder, stem, error);
			if (made == NULL) {
				discard (hidden);
			}
			extract_run_clear (&run);
			return made;
		}

		discard (hidden);
		/* a full disk is no wrong password */
		wrong = run.asked && run.password != NULL &&
			(run.error == NULL || run.error->domain != G_IO_ERROR);
		if (run.gave_up) {
			g_set_error_literal (error, G_IO_ERROR, G_IO_ERROR_CANCELLED, _("No password was given."));
		} else if (wrong && !g_cancellable_is_cancelled (cancellable)) {
			/* the password was wrong: ask again, in a new try */
			again = TRUE;
			continue;
		} else {
			g_propagate_error (error, g_steal_pointer (&local));
		}
		extract_run_clear (&run);
		return NULL;
	}
}

/* One compression: what autoar reported. */
typedef struct {
	const NemoArchiveCalls *calls;
	GError *error;
	gboolean completed;
} CompressRun;

static void
compress_progress (AutoarCompressor *compressor, guint64 done, guint files, gpointer data)
{
	CompressRun *run = data;

	(void) files;
	if (run->calls != NULL && run->calls->progress != NULL) {
		run->calls->progress (done, autoar_compressor_get_size (compressor), run->calls->data);
	}
}

static void
compress_error (AutoarCompressor *compressor, GError *error, gpointer data)
{
	CompressRun *run = data;

	(void) compressor;
	if (run->error == NULL) {
		run->error = g_error_copy (error);
	}
}

static void
compress_completed (AutoarCompressor *compressor, gpointer data)
{
	CompressRun *run = data;

	(void) compressor;
	run->completed = TRUE;
}

GFile *
nemo_archive_compress (GList *files, GFile *folder, const char *name,
		       NemoArchiveKind kind, const char *password,
		       const NemoArchiveCalls *calls,
		       GCancellable *cancellable, GError **error)
{
	static const AutoarFormat formats[] = {
		AUTOAR_FORMAT_ZIP, AUTOAR_FORMAT_TAR, AUTOAR_FORMAT_7ZIP
	};
	static const AutoarFilter filters[] = {
		AUTOAR_FILTER_NONE, AUTOAR_FILTER_XZ, AUTOAR_FILTER_NONE
	};
	const char *ext = nemo_archive_extension (kind);
	g_autoptr (GFile) part = NULL;
	g_autoptr (GError) local = NULL;
	CompressRun run = { NULL, NULL, FALSE };
	g_autoptr (GHashTable) names = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
	GFile *made = NULL;
	AutoarCompressor *compressor;
	GList *l;

	if (calls == NULL) {
		static const NemoArchiveCalls none = { NULL, NULL, NULL };

		calls = &none;
	}
	run.calls = calls;

	/* from a list of what was found in many folders, say */
	for (l = files; l != NULL; l = l->next) {
		char *base = g_file_get_basename (l->data);

		if (g_hash_table_contains (names, base)) {
			g_set_error (error, G_IO_ERROR, G_IO_ERROR_EXISTS,
				     _("Two of the items are called \"%s\". Rename one, or compress them one after the other."), base);
			g_free (base);
			return NULL;
		}
		g_hash_table_add (names, base);
	}

	part = make_part_file (folder, name, ext, error);
	if (part == NULL) {
		return NULL;
	}

	/* autoar takes its own references to FILES, so the caller keeps its list */
	compressor = autoar_compressor_new (files, part, formats[kind], filters[kind], FALSE);
	autoar_compressor_set_output_is_dest (compressor, TRUE);
	autoar_compressor_set_notify_interval (compressor, NOTIFY_INTERVAL);
	if (kind == NEMO_ARCHIVE_ZIP && password != NULL && password[0] != '\0') {
		autoar_compressor_set_passphrase (compressor, password);
	}
	g_signal_connect (compressor, "progress", G_CALLBACK (compress_progress), &run);
	g_signal_connect (compressor, "error", G_CALLBACK (compress_error), &run);
	g_signal_connect (compressor, "completed", G_CALLBACK (compress_completed), &run);

	autoar_compressor_start (compressor, cancellable);

	if (!g_cancellable_set_error_if_cancelled (cancellable, &local)) {
		if (run.error != NULL) {
			g_propagate_error (&local, g_steal_pointer (&run.error));
		} else if (!run.completed) {
			g_set_error_literal (&local, G_IO_ERROR, G_IO_ERROR_FAILED,
					     _("The items could not be compressed."));
		}
	}
	g_object_unref (compressor);
	g_clear_error (&run.error);
	if (local != NULL) {
		discard (part);
		g_propagate_error (error, g_steal_pointer (&local));
		return NULL;
	}

	made = move_numbered (part, folder, name, ext, error);
	if (made == NULL) {
		discard (part);
	}
	return made;
}

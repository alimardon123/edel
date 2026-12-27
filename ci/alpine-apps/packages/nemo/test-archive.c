/* Tests for libnemo-private/nemo-archive.c on real files in a temporary
 * folder: packing and unpacking for each kind, passwords, the names of what
 * lands, damaged and hostile archives, and cancelling.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <config.h>

#include <errno.h>
#include <locale.h>
#include <stdlib.h>
#include <stdarg.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include <glib.h>
#include <glib/gstdio.h>
#include <gio/gio.h>

#include <libnemo-private/nemo-archive.h>

#define PLAIN_SENTENCE "The file is damaged or is not an archive that can be opened here."

/* What the test's password questions answer, in order, and what they were asked. */
typedef struct {
	GCancellable *cancellable;  /* cancelled from the progress call when cancel_at_progress */
	gboolean cancel_at_progress;
	int progress_calls;
	const char *answers[4];     /* NULL after the last one: the person gives up */
	int asked;
	gboolean again[4];
} Calls;

static void
calls_progress (guint64 done, guint64 whole, gpointer data)
{
	Calls *calls = data;

	(void) whole;
	calls->progress_calls++;
	if (calls->cancel_at_progress && done > 0) {
		g_cancellable_cancel (calls->cancellable);
	}
}

static char *
calls_password (const char *name, gboolean again, gpointer data)
{
	Calls *calls = data;
	int index = calls->asked < 3 ? calls->asked : 3;
	const char *answer;

	(void) name;
	answer = calls->answers[index];
	if (calls->asked < 4) {
		calls->again[calls->asked] = again;
	}
	calls->asked++;
	return answer != NULL ? g_strdup (answer) : NULL;
}

static NemoArchiveCalls
calls_for (Calls *calls, gboolean password)
{
	NemoArchiveCalls out;

	out.progress = calls_progress;
	out.password = password ? calls_password : NULL;
	out.data = calls;
	return out;
}

/* Paths and files */

static char *
join (const char *a, const char *b)
{
	return g_build_filename (a, b, NULL);
}

static void
write_text (const char *path, const char *text)
{
	GError *error = NULL;

	g_assert_true (g_file_set_contents (path, text, -1, &error));
	g_assert_no_error (error);
}

/* The content of PATH; LENGTH gets its size, which may hold NUL bytes. */
static char *
read_bytes (const char *path, gsize *length)
{
	GError *error = NULL;
	char *text = NULL;

	g_assert_true (g_file_get_contents (path, &text, length, &error));
	g_assert_no_error (error);
	return text;
}

static char *
read_text (const char *path)
{
	gsize length = 0;

	return read_bytes (path, &length);
}

static void
make_dir (const char *path)
{
	g_assert_cmpint (g_mkdir (path, 0755), ==, 0);
}

/* Removes PATH and all in it. Never follows a link. */
static void
remove_path (const char *path)
{
	struct stat st;

	if (lstat (path, &st) != 0) {
		return;
	}
	if (S_ISDIR (st.st_mode)) {
		GError *error = NULL;
		GDir *dir = g_dir_open (path, 0, &error);
		const char *name;

		g_assert_no_error (error);
		while ((name = g_dir_read_name (dir)) != NULL) {
			g_autofree char *child = join (path, name);

			remove_path (child);
		}
		g_dir_close (dir);
		g_assert_cmpint (g_rmdir (path), ==, 0);
	} else {
		g_assert_cmpint (g_unlink (path), ==, 0);
	}
}

/* Removes the folder a test made, when the test ends. */
static void
remove_root (gpointer data)
{
	remove_path (data);
	g_free (data);
}

/* A fresh temporary folder, removed when the test ends. */
static char *
temp_root (void)
{
	GError *error = NULL;
	char *root = g_dir_make_tmp ("archive-test-XXXXXX", &error);

	g_assert_no_error (error);
	g_test_queue_destroy (remove_root, g_strdup (root));
	return root;
}

/* The names in DIR, sorted. */
static GList *
names_in (const char *dir_path)
{
	GError *error = NULL;
	GDir *dir = g_dir_open (dir_path, 0, &error);
	const char *name;
	GList *names = NULL;

	g_assert_no_error (error);
	while ((name = g_dir_read_name (dir)) != NULL) {
		names = g_list_prepend (names, g_strdup (name));
	}
	g_dir_close (dir);
	return g_list_sort (names, (GCompareFunc) g_strcmp0);
}

static void
assert_names (const char *dir_path, const char *first, ...)
{
	GList *actual = names_in (dir_path);
	GList *expected = NULL;
	GList *l;
	const char *name;
	va_list args;

	va_start (args, first);
	for (name = first; name != NULL; name = va_arg (args, const char *)) {
		expected = g_list_prepend (expected, g_strdup (name));
	}
	va_end (args);
	expected = g_list_sort (expected, (GCompareFunc) g_strcmp0);

	for (l = actual; l != NULL; l = l->next) {
		g_test_message ("  in %s: %s", dir_path, (char *) l->data);
	}
	g_assert_cmpuint (g_list_length (actual), ==, g_list_length (expected));
	for (l = expected; l != NULL; l = l->next) {
		g_assert_nonnull (g_list_find_custom (actual, l->data, (GCompareFunc) g_strcmp0));
	}
	g_list_free_full (actual, g_free);
	g_list_free_full (expected, g_free);
}

/* The tree the round trips pack. */
static void
make_tree (const char *tree)
{
	g_autofree char *data = join (tree, "data");
	g_autofree char *sub = join (data, "sub");
	g_autofree char *empty = join (data, "empty");
	g_autofree char *cyr = join (data, "Кириллица.txt");
	g_autofree char *script = join (data, "run.sh");
	g_autofree char *link = join (data, "link");
	g_autofree char *inner = join (sub, "inner.txt");
	g_autofree char *plain = join (data, "plain.txt");

	make_dir (tree);
	make_dir (data);
	make_dir (sub);
	make_dir (empty);
	write_text (plain, "hello plain\n");
	write_text (inner, "inner text\n");
	write_text (cyr, "кириллица\n");
	write_text (script, "#!/bin/sh\necho hi\n");
	g_assert_cmpint (chmod (script, 0755), ==, 0);
	g_assert_cmpint (symlink ("plain.txt", link), ==, 0);
}

/* Checks that every entry of EXPECTED is in ACTUAL, with the same content,
 * and that ACTUAL has nothing more. Links are compared as links. Modes are
 * compared only when MODES is TRUE. */
static void
compare_trees (const char *expected, const char *actual, gboolean modes)
{
	GList *names = names_in (expected);
	GList *actual_names = names_in (actual);
	GList *l;

	g_assert_cmpuint (g_list_length (names), ==, g_list_length (actual_names));
	g_list_free_full (actual_names, g_free);
	for (l = names; l != NULL; l = l->next) {
		g_autofree char *ep = join (expected, l->data);
		g_autofree char *ap = join (actual, l->data);
		struct stat est, ast;

		g_assert_cmpint (lstat (ep, &est), ==, 0);
		g_assert_cmpint (lstat (ap, &ast), ==, 0);
		g_assert_cmpint (S_ISLNK (est.st_mode), ==, S_ISLNK (ast.st_mode));
		g_assert_cmpint (S_ISDIR (est.st_mode), ==, S_ISDIR (ast.st_mode));

		if (S_ISLNK (est.st_mode)) {
			char eb[256] = { 0 }, ab[256] = { 0 };

			g_assert_cmpint (readlink (ep, eb, sizeof eb - 1), >, 0);
			g_assert_cmpint (readlink (ap, ab, sizeof ab - 1), >, 0);
			g_assert_cmpstr (eb, ==, ab);
		} else if (S_ISDIR (est.st_mode)) {
			compare_trees (ep, ap, modes);
		} else {
			g_autofree char *et = read_text (ep);
			g_autofree char *at = read_text (ap);

			g_assert_cmpstr (et, ==, at);
			if (modes) {
				g_assert_cmpint (est.st_mode & 0777, ==, ast.st_mode & 0777);
			}
		}
	}
	g_list_free_full (names, g_free);
}

/* Packing and unpacking */

static GFile *
file_for (const char *path)
{
	return g_file_new_for_path (path);
}

static GList *
files_list (const char *first, ...)
{
	GList *list = NULL;
	const char *path;
	va_list args;

	va_start (args, first);
	for (path = first; path != NULL; path = va_arg (args, const char *)) {
		list = g_list_append (list, file_for (path));
	}
	va_end (args);
	return list;
}

static void
free_files (GList *files)
{
	g_list_free_full (files, g_object_unref);
}

static void
test_round_trip (gconstpointer data)
{
	NemoArchiveKind kind = GPOINTER_TO_INT (data);
	g_autofree char *root = temp_root ();
	g_autofree char *tree = join (root, "tree");
	g_autofree char *out = join (root, "out");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *data_dir = join (tree, "data");
	g_autofree char *single = join (tree, "single.txt");
	g_autofree char *archive_name = g_strconcat ("pack", nemo_archive_extension (kind), NULL);
	g_autofree char *archive_path = join (out, archive_name);
	g_autofree char *packed = join (dest, "pack");
	g_autoptr (GError) error = NULL;
	GList *files;
	GFile *archive;
	GFile *made;
	Calls calls = { NULL, };

	make_tree (tree);
	write_text (single, "single\n");
	make_dir (out);
	make_dir (dest);

	files = files_list (data_dir, single, NULL);
	archive = nemo_archive_compress (files, file_for (out), "pack", kind, NULL, NULL, NULL, &error);
	free_files (files);
	g_assert_no_error (error);
	g_assert_nonnull (archive);
	g_assert_true (g_file_query_exists (archive, NULL));
	g_object_unref (archive);

	made = nemo_archive_extract (file_for (archive_path), file_for (dest),
				     &(NemoArchiveCalls) { calls_progress, NULL, &calls }, NULL, &error);
	g_assert_no_error (error);
	g_assert_nonnull (made);
	g_assert_cmpstr (g_file_peek_path (made), ==, packed);
	g_object_unref (made);

	g_test_message ("%s: content and links match (modes %s)", archive_name,
			kind == NEMO_ARCHIVE_TAR_XZ ? "checked" : "not checked");
	compare_trees (tree, packed, kind == NEMO_ARCHIVE_TAR_XZ);
	assert_names (dest, "pack", NULL);
}

static void
test_one_thing_lands_without_folder (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *out = join (root, "out");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *src = join (root, "one.txt");
	g_autofree char *mine = join (dest, "one.txt");
	g_autofree char *archive_path = join (out, "one.zip");
	g_autoptr (GError) error = NULL;
	g_autofree char *text = NULL;
	GList *files;
	GFile *archive;
	GFile *made;

	make_dir (out);
	make_dir (dest);
	write_text (src, "one\n");

	files = files_list (src, NULL);
	archive = nemo_archive_compress (files, file_for (out), "one", NEMO_ARCHIVE_ZIP, NULL, NULL, NULL, &error);
	free_files (files);
	g_assert_no_error (error);
	g_object_unref (archive);

	made = nemo_archive_extract (file_for (archive_path), file_for (dest), NULL, NULL, &error);
	g_assert_no_error (error);
	g_assert_cmpstr (g_file_peek_path (made), ==, mine);
	g_object_unref (made);
	assert_names (dest, "one.txt", NULL);
	text = read_text (mine);
	g_assert_cmpstr (text, ==, "one\n");

	/* a name that is taken gets a number, the file in the way stays */
	write_text (mine, "mine\n");
	made = nemo_archive_extract (file_for (archive_path), file_for (dest), NULL, NULL, &error);
	g_assert_no_error (error);
	g_assert_cmpstr (g_file_peek_path (made), ==, join (dest, "one 2.txt"));
	g_object_unref (made);
	g_free (text);
	text = read_text (mine);
	g_assert_cmpstr (text, ==, "mine\n");
	g_free (text);
	text = read_text (join (dest, "one 2.txt"));
	g_assert_cmpstr (text, ==, "one\n");
	assert_names (dest, "one.txt", "one 2.txt", NULL);
}

static void
test_several_land_in_folder (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *out = join (root, "out");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *a = join (root, "a.txt");
	g_autofree char *b = join (root, "b.txt");
	g_autofree char *archive_path = join (out, "two.zip");
	g_autofree char *first = join (dest, "two");
	g_autoptr (GError) error = NULL;
	GList *files;
	GFile *archive;
	GFile *made;

	make_dir (out);
	make_dir (dest);
	write_text (a, "a\n");
	write_text (b, "b\n");

	files = files_list (a, b, NULL);
	archive = nemo_archive_compress (files, file_for (out), "two", NEMO_ARCHIVE_ZIP, NULL, NULL, NULL, &error);
	free_files (files);
	g_assert_no_error (error);
	g_object_unref (archive);

	made = nemo_archive_extract (file_for (archive_path), file_for (dest), NULL, NULL, &error);
	g_assert_no_error (error);
	g_assert_cmpstr (g_file_peek_path (made), ==, first);
	g_object_unref (made);
	assert_names (first, "a.txt", "b.txt", NULL);

	/* the folder's name is taken now: the new one gets a number, and the
	 * existing folder is left alone */
	made = nemo_archive_extract (file_for (archive_path), file_for (dest), NULL, NULL, &error);
	g_assert_no_error (error);
	g_assert_cmpstr (g_file_peek_path (made), ==, join (dest, "two 2"));
	g_object_unref (made);
	assert_names (first, "a.txt", "b.txt", NULL);
	assert_names (dest, "two", "two 2", NULL);
}

static void
test_empty_archive_makes_empty_folder (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *dest = join (root, "dest");
	g_autofree char *archive_path = join (root, "empty.zip");
	g_autofree char *made_path = join (dest, "empty");
	g_autoptr (GError) error = NULL;
	GFile *made;

	make_dir (dest);
	{
		g_autofree char *script = g_strdup ("import sys, zipfile\nzipfile.ZipFile(sys.argv[1], 'w').close()\n");
		char *argv[] = { "python3", "-I", "-c", script, archive_path, NULL };
		int status = 0;

		if (!g_spawn_sync (NULL, argv, NULL, G_SPAWN_SEARCH_PATH | G_SPAWN_STDERR_TO_DEV_NULL,
				   NULL, NULL, NULL, NULL, &status, &error)) {
			g_test_skip ("python3 is not available");
			return;
		}
		g_assert_no_error (error);
		g_assert_cmpint (status, ==, 0);
	}

	made = nemo_archive_extract (file_for (archive_path), file_for (dest), NULL, NULL, &error);
	g_assert_no_error (error);
	g_assert_cmpstr (g_file_peek_path (made), ==, made_path);
	g_object_unref (made);
	assert_names (made_path, NULL);
}

/* Passwords */

static void
test_password_right_wrong_and_given_up (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *tree = join (root, "tree");
	g_autofree char *out = join (root, "out");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *archive_path = join (out, "secret.zip");
	g_autofree char *packed = join (dest, "secret");
	g_autofree char *single = join (tree, "note.txt");
	g_autoptr (GError) error = NULL;
	GList *files;
	GFile *archive;
	GFile *made;
	Calls calls = { NULL, };
	NemoArchiveCalls with_password;

	make_tree (tree);
	write_text (single, "note\n");
	make_dir (out);
	make_dir (dest);

	files = files_list (join (tree, "data"), single, NULL);
	archive = nemo_archive_compress (files, file_for (out), "secret", NEMO_ARCHIVE_ZIP, "right", NULL, NULL, &error);
	free_files (files);
	g_assert_no_error (error);
	g_object_unref (archive);

	/* a wrong one, then the right one: the second question says so */
	calls.answers[0] = "wrong";
	calls.answers[1] = "right";
	with_password = calls_for (&calls, TRUE);
	made = nemo_archive_extract (file_for (archive_path), file_for (dest), &with_password, NULL, &error);
	g_assert_no_error (error);
	g_assert_cmpstr (g_file_peek_path (made), ==, packed);
	g_object_unref (made);
	g_assert_cmpint (calls.asked, ==, 2);
	g_assert_false (calls.again[0]);
	g_assert_true (calls.again[1]);
	compare_trees (tree, packed, FALSE);
	assert_names (dest, "secret", NULL);
	g_test_message ("two questions, the second said the first was wrong");

	/* given up: nothing new, and the error says so */
	remove_path (packed);
	memset (&calls, 0, sizeof calls);
	calls.answers[0] = "wrong";
	calls.answers[1] = NULL;
	with_password = calls_for (&calls, TRUE);
	made = nemo_archive_extract (file_for (archive_path), file_for (dest), &with_password, NULL, &error);
	g_assert_null (made);
	g_assert_error (error, G_IO_ERROR, G_IO_ERROR_CANCELLED);
	g_clear_error (&error);
	assert_names (dest, NULL);
}

/* Damaged and hostile archives */

static void
test_damaged_zip_leaves_nothing (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *tree = join (root, "tree");
	g_autofree char *out = join (root, "out");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *whole = join (out, "whole.zip");
	g_autofree char *cut = join (dest, "cut.zip");
	g_autofree char *fake = join (dest, "fake.zip");
	g_autofree char *full = NULL;
	g_autoptr (GError) error = NULL;
	GList *files;
	GFile *archive;
	GFile *made;
	gsize size = 0;

	make_tree (tree);
	make_dir (out);
	make_dir (dest);

	files = files_list (join (tree, "data"), NULL);
	archive = nemo_archive_compress (files, file_for (out), "whole", NEMO_ARCHIVE_ZIP, NULL, NULL, NULL, &error);
	free_files (files);
	g_assert_no_error (error);
	g_object_unref (archive);

	full = read_bytes (whole, &size);
	g_assert_true (g_file_set_contents (cut, full, size / 2, &error));
	g_assert_no_error (error);

	made = nemo_archive_extract (file_for (cut), file_for (dest), NULL, NULL, &error);
	g_assert_null (made);
	g_assert_error (error, G_IO_ERROR, G_IO_ERROR_INVALID_DATA);
	g_assert_cmpstr (error->message, ==, PLAIN_SENTENCE);
	g_clear_error (&error);
	assert_names (dest, "cut.zip", NULL);

	/* a text file with the name of an archive */
	write_text (fake, "hello, this is not a zip\n");
	made = nemo_archive_extract (file_for (fake), file_for (dest), NULL, NULL, &error);
	g_assert_null (made);
	g_assert_error (error, G_IO_ERROR, G_IO_ERROR_INVALID_DATA);
	g_assert_cmpstr (error->message, ==, PLAIN_SENTENCE);
	g_clear_error (&error);
	assert_names (dest, "cut.zip", "fake.zip", NULL);
}

static gboolean
run_python (const char *script, const char *a, const char *b, const char *c, const char *d, gboolean *missing)
{
	char *argv[] = { "python3", "-I", "-c", (char *) script, (char *) a, (char *) b, (char *) c, (char *) d, NULL };
	g_autoptr (GError) error = NULL;
	int status = 0;

	*missing = FALSE;
	if (!g_spawn_sync (NULL, argv, NULL, G_SPAWN_SEARCH_PATH | G_SPAWN_STDERR_TO_DEV_NULL,
			   NULL, NULL, NULL, NULL, &status, &error)) {
		*missing = TRUE;
		return FALSE;
	}
	return status == 0;
}

static const char evil_script[] =
	"import sys, io, os, tarfile, zipfile\n"
	"out, outside, abs_tar, abs_zip = sys.argv[1:5]\n"
	"with tarfile.open(os.path.join(out, 'evil.tar'), 'w') as t:\n"
	"    def add(name, data):\n"
	"        ti = tarfile.TarInfo(name)\n"
	"        ti.size = len(data)\n"
	"        t.addfile(ti, io.BytesIO(data))\n"
	"    add('../evil-up.txt', b'up')\n"
	"    add(abs_tar, b'absolute')\n"
	"    ti = tarfile.TarInfo('lnk')\n"
	"    ti.type = tarfile.SYMTYPE\n"
	"    ti.linkname = outside\n"
	"    t.addfile(ti)\n"
	"    add('lnk/x.txt', b'through the link')\n"
	"with zipfile.ZipFile(os.path.join(out, 'evil.zip'), 'w') as z:\n"
	"    z.writestr('../evil-zip.txt', b'up')\n"
	"    z.writestr(abs_zip, b'absolute')\n";

static void
test_hostile_archives_write_nothing_outside (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *evil = join (root, "evil");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *outside = join (root, "outside");
	g_autofree char *up_tar = join (root, "evil-up.txt");
	g_autofree char *up_zip = join (root, "evil-zip.txt");
	g_autofree char *abs_tar = g_strdup_printf ("/tmp/evil-abs-%d.txt", (int) getpid ());
	g_autofree char *abs_zip = g_strdup_printf ("/tmp/evil-zip-abs-%d.txt", (int) getpid ());
	g_autofree char *through = join (outside, "x.txt");
	g_autofree char *tar_path = join (evil, "evil.tar");
	g_autofree char *zip_path = join (evil, "evil.zip");
	gboolean missing = FALSE;
	g_autoptr (GError) error = NULL;
	GFile *made;

	make_dir (evil);
	make_dir (dest);
	make_dir (outside);
	if (!run_python (evil_script, evil, outside, abs_tar, abs_zip, &missing)) {
		g_test_skip (missing ? "python3 is not available" : "python3 could not make the archives");
		return;
	}

	made = nemo_archive_extract (file_for (tar_path), file_for (dest), NULL, NULL, &error);
	g_clear_object (&made);
	g_clear_error (&error);
	made = nemo_archive_extract (file_for (zip_path), file_for (dest), NULL, NULL, &error);
	g_clear_object (&made);
	g_clear_error (&error);

	g_assert_false (g_file_test (up_tar, G_FILE_TEST_EXISTS));
	g_assert_false (g_file_test (up_zip, G_FILE_TEST_EXISTS));
	g_assert_false (g_file_test (join (dest, "evil-up.txt"), G_FILE_TEST_EXISTS));
	g_assert_false (g_file_test (join (dest, "evil-zip.txt"), G_FILE_TEST_EXISTS));
	g_assert_false (g_file_test (abs_tar, G_FILE_TEST_EXISTS));
	g_assert_false (g_file_test (abs_zip, G_FILE_TEST_EXISTS));
	g_assert_false (g_file_test (through, G_FILE_TEST_EXISTS));
	assert_names (outside, NULL);
}

/* Cancelling */

static void
test_cancel_leaves_nothing (void)
{
	g_autofree char *root = temp_root ();
	g_autofree char *tree = join (root, "tree");
	g_autofree char *big = join (tree, "big");
	g_autofree char *out = join (root, "out");
	g_autofree char *dest = join (root, "dest");
	g_autofree char *archive_path = join (out, "many.zip");
	g_autoptr (GError) error = NULL;
	g_autoptr (GCancellable) cancellable = g_cancellable_new ();
	GList *files;
	GFile *archive;
	GFile *made;
	Calls calls = { NULL, };
	NemoArchiveCalls with_calls;
	gchar *blob;
	int i;

	make_dir (tree);
	make_dir (big);
	make_dir (out);
	make_dir (dest);
	blob = g_malloc0 (64 * 1024);
	for (i = 0; i < 300; i++) {
		g_autofree char *name = g_strdup_printf ("%s/f%03d.bin", big, i);

		g_assert_true (g_file_set_contents (name, blob, 64 * 1024, &error));
		g_assert_no_error (error);
	}
	g_free (blob);

	files = files_list (big, NULL);
	archive = nemo_archive_compress (files, file_for (out), "many", NEMO_ARCHIVE_ZIP, NULL, NULL, NULL, &error);
	free_files (files);
	g_assert_no_error (error);
	g_object_unref (archive);

	/* cancel as soon as the extraction reports progress */
	calls.cancellable = cancellable;
	calls.cancel_at_progress = TRUE;
	with_calls = calls_for (&calls, FALSE);
	made = nemo_archive_extract (file_for (archive_path), file_for (dest), &with_calls, cancellable, &error);
	g_assert_null (made);
	g_assert_error (error, G_IO_ERROR, G_IO_ERROR_CANCELLED);
	g_clear_error (&error);
	g_test_message ("extraction cancelled after %d progress calls", calls.progress_calls);
	assert_names (dest, NULL);

	/* and the same for packing */
	{
		g_autoptr (GCancellable) second = g_cancellable_new ();
		GList *again = files_list (big, NULL);

		calls.cancellable = second;
		calls.progress_calls = 0;
		with_calls = calls_for (&calls, FALSE);
		archive = nemo_archive_compress (again, file_for (out), "never", NEMO_ARCHIVE_ZIP, NULL, &with_calls, second, &error);
		free_files (again);
		g_assert_null (archive);
		g_assert_error (error, G_IO_ERROR, G_IO_ERROR_CANCELLED);
		g_clear_error (&error);
		assert_names (out, "many.zip", NULL);
	}
}

/* Mime types */

static void
test_mime_types (void)
{
	g_assert_true (nemo_archive_is ("application/zip"));
	g_assert_true (nemo_archive_is ("application/x-7z-compressed"));
	g_assert_true (nemo_archive_is ("application/vnd.rar"));
	g_assert_true (nemo_archive_is ("application/x-compressed-tar"));
	g_assert_true (nemo_archive_is ("application/x-xz-compressed-tar"));
	g_assert_true (nemo_archive_is ("application/x-tar"));
	g_assert_true (nemo_archive_is ("application/gzip"));
	g_assert_true (nemo_archive_is ("application/x-gzip"));
	g_assert_true (nemo_archive_is ("application/x-xz"));
	g_assert_true (nemo_archive_is ("application/zstd"));
	g_assert_true (nemo_archive_is ("application/x-lha"));
	g_assert_true (nemo_archive_is ("application/x-cpio"));

	g_assert_false (nemo_archive_is ("application/vnd.openxmlformats-officedocument.wordprocessingml.document"));
	g_assert_false (nemo_archive_is ("application/java-archive"));
	g_assert_false (nemo_archive_is ("application/vnd.android.package-archive"));
	g_assert_false (nemo_archive_is ("application/epub+zip"));
	g_assert_false (nemo_archive_is ("application/x-iso9660-image"));
	g_assert_false (nemo_archive_is ("text/plain"));
	g_assert_false (nemo_archive_is (NULL));

	g_assert_true (nemo_archive_has_folders ("application/zip"));
	g_assert_true (nemo_archive_has_folders ("application/x-compressed-tar"));
	g_assert_true (nemo_archive_has_folders ("application/x-lha"));
	g_assert_false (nemo_archive_has_folders ("application/gzip"));
	g_assert_false (nemo_archive_has_folders ("application/x-xz"));
	g_assert_false (nemo_archive_has_folders (NULL));

	g_assert_cmpstr (nemo_archive_extension (NEMO_ARCHIVE_ZIP), ==, ".zip");
	g_assert_cmpstr (nemo_archive_extension (NEMO_ARCHIVE_TAR_XZ), ==, ".tar.xz");
	g_assert_cmpstr (nemo_archive_extension (NEMO_ARCHIVE_7Z), ==, ".7z");
}

int
main (int argc, char **argv)
{
	/* as Nemo's own main does; the names need a UTF-8 locale, which Edel OS
	 * always has, so the test asks for one when the runner gives none */
	setlocale (LC_ALL, "");
	if (MB_CUR_MAX == 1) {
		setlocale (LC_CTYPE, "C.UTF-8");
	}
	g_test_init (&argc, &argv, NULL);

	g_test_add_data_func ("/archive/round-trip/zip", GINT_TO_POINTER (NEMO_ARCHIVE_ZIP), test_round_trip);
	g_test_add_data_func ("/archive/round-trip/tar-xz", GINT_TO_POINTER (NEMO_ARCHIVE_TAR_XZ), test_round_trip);
	g_test_add_data_func ("/archive/round-trip/7z", GINT_TO_POINTER (NEMO_ARCHIVE_7Z), test_round_trip);
	g_test_add_func ("/archive/one-thing-without-folder", test_one_thing_lands_without_folder);
	g_test_add_func ("/archive/several-in-folder", test_several_land_in_folder);
	g_test_add_func ("/archive/empty-archive", test_empty_archive_makes_empty_folder);
	g_test_add_func ("/archive/password", test_password_right_wrong_and_given_up);
	g_test_add_func ("/archive/damaged", test_damaged_zip_leaves_nothing);
	g_test_add_func ("/archive/hostile", test_hostile_archives_write_nothing_outside);
	g_test_add_func ("/archive/cancel", test_cancel_leaves_nothing);
	g_test_add_func ("/archive/mime-types", test_mime_types);

	return g_test_run ();
}

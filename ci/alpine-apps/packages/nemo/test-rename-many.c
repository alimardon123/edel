/* Tests for renaming many files at once: the new names, the problems with
 * them, and the renames on real files, with every file's contents checked.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#include <glib.h>
#include <glib/gstdio.h>
#include <gio/gio.h>

#include <libnemo-private/nemo-rename-many.h>

/* Makes an empty folder of our own to test in. */
static char *
make_dir (void)
{
	g_autoptr (GError) error = NULL;
	char *dir = g_dir_make_tmp ("rename-many-XXXXXX", &error);

	g_assert_no_error (error);
	return dir;
}

/* Removes the folder made by make_dir and everything in it. */
static void
remove_tree (const char *path)
{
	g_autoptr (GDir) dir = g_dir_open (path, 0, NULL);
	const char *name;

	if (dir != NULL) {
		while ((name = g_dir_read_name (dir)) != NULL) {
			g_autofree char *child = g_build_filename (path, name, NULL);

			if (g_file_test (child, G_FILE_TEST_IS_DIR)) {
				remove_tree (child);
			} else {
				g_unlink (child);
			}
		}
	}
	g_rmdir (path);
}

static void
make_file (const char *dir, const char *name, const char *content)
{
	g_autofree char *path = g_build_filename (dir, name, NULL);
	g_autoptr (GError) error = NULL;

	g_assert_true (g_file_set_contents (path, content, -1, &error));
	g_assert_no_error (error);
}

static char *
contents_of (const char *dir, const char *name)
{
	g_autofree char *path = g_build_filename (dir, name, NULL);
	g_autoptr (GError) error = NULL;
	char *text = NULL;

	g_assert_true (g_file_get_contents (path, &text, NULL, &error));
	g_assert_no_error (error);
	return text;
}

static gboolean
exists (const char *dir, const char *name)
{
	g_autofree char *path = g_build_filename (dir, name, NULL);

	return g_file_test (path, G_FILE_TEST_EXISTS);
}

/* One file per name in DIR, the contents being the name. */
static GPtrArray *
files_in (const char *dir, const char * const *names)
{
	GPtrArray *files = g_ptr_array_new_with_free_func (g_object_unref);
	guint i;

	for (i = 0; names[i] != NULL; i++) {
		g_autofree char *path = g_build_filename (dir, names[i], NULL);

		g_ptr_array_add (files, g_file_new_for_path (path));
	}
	return files;
}

/* The names as an array the rename takes over. */
static char **
strv_of (const char * const *names)
{
	return g_strdupv ((char **) names);
}

typedef struct {
	GMainLoop *loop;
	gboolean ok;
	GError *error;
	GPtrArray *renamed;
} Run;

static void
run_done (GObject *source, GAsyncResult *result, gpointer data)
{
	Run *run = data;

	run->ok = nemo_rename_many_finish (result, &run->renamed, &run->error);
	g_main_loop_quit (run->loop);
}

/* Runs the rename and waits for it to end. */
static gboolean
run_rename (GPtrArray *files, char **names, Run *run)
{
	run->loop = g_main_loop_new (NULL, FALSE);
	run->error = NULL;
	run->renamed = NULL;
	nemo_rename_many_async (files, names, NULL, run_done, run);
	g_main_loop_run (run->loop);
	g_main_loop_unref (run->loop);
	return run->ok;
}

static void
run_clear (Run *run)
{
	g_clear_error (&run->error);
	if (run->renamed != NULL) {
		g_ptr_array_unref (run->renamed);
		run->renamed = NULL;
	}
}

static void
test_replace (void)
{
	const char * const names[] = { "a cat.txt", "catalog", "Cat", "dog", "cats cat", NULL };
	char **out;

	out = nemo_rename_many_replace (names, "cat", "bird");
	g_assert_cmpstr (out[0], ==, "a bird.txt");
	g_assert_cmpstr (out[1], ==, "birdalog");
	g_assert_cmpstr (out[2], ==, "Cat");
	g_assert_cmpstr (out[3], ==, "dog");
	g_assert_cmpstr (out[4], ==, "birds bird");
	g_assert_null (out[5]);
	g_strfreev (out);

	out = nemo_rename_many_replace (names, "", "bird");
	g_assert_cmpstr (out[0], ==, "a cat.txt");
	g_assert_cmpstr (out[4], ==, "cats cat");
	g_strfreev (out);
}

static void
test_number_digits (void)
{
	const guint counts[] = { 9, 10, 100 };
	guint c;

	for (c = 0; c < G_N_ELEMENTS (counts); c++) {
		guint count = counts[c];
		g_auto (GStrv) names = g_new0 (char *, count + 1);
		g_auto (GStrv) out = NULL;
		gboolean *folders = g_new0 (gboolean, count);
		guint i;

		for (i = 0; i < count; i++) {
			names[i] = g_strdup ("f.jpg");
		}
		out = nemo_rename_many_number ((const char * const *) names, folders, "NAME", 1);

		if (count == 9) {
			g_assert_cmpstr (out[0], ==, "NAME 1.jpg");
			g_assert_cmpstr (out[8], ==, "NAME 9.jpg");
		} else if (count == 10) {
			g_assert_cmpstr (out[0], ==, "NAME 01.jpg");
			g_assert_cmpstr (out[9], ==, "NAME 10.jpg");
		} else {
			g_assert_cmpstr (out[0], ==, "NAME 001.jpg");
			g_assert_cmpstr (out[99], ==, "NAME 100.jpg");
		}
		g_free (folders);
	}
}

static void
test_number (void)
{
	const char * const names[] = { "a.jpg", "b", "c.tar.gz", NULL };
	const gboolean folders[] = { FALSE, TRUE, FALSE };
	char **out;

	/* a folder keeps no extension and a .tar.gz keeps all of it */
	out = nemo_rename_many_number (names, folders, "NAME", 1);
	g_assert_cmpstr (out[0], ==, "NAME 1.jpg");
	g_assert_cmpstr (out[1], ==, "NAME 2");
	g_assert_cmpstr (out[2], ==, "NAME 3.tar.gz");
	g_strfreev (out);

	/* a one letter name keeps its double extension too */
	{
		const char * const single[] = { "a.tar.gz", ".bashrc", "x.", NULL };
		const gboolean none[] = { FALSE, FALSE, FALSE };

		out = nemo_rename_many_number (single, none, "N", 1);
		g_assert_cmpstr (out[0], ==, "N 1.tar.gz");
		g_assert_cmpstr (out[1], ==, "N 2");
		g_assert_cmpstr (out[2], ==, "N 3");
		g_strfreev (out);
	}

	/* with no NAME only the number is left */
	out = nemo_rename_many_number (names, folders, "", 5);
	g_assert_cmpstr (out[0], ==, "5.jpg");
	g_assert_cmpstr (out[1], ==, "6");
	g_assert_cmpstr (out[2], ==, "7.tar.gz");
	g_strfreev (out);
}

static void
test_problem_kinds (void)
{
	g_autofree char *dir = make_dir ();
	g_autoptr (GPtrArray) files = NULL;
	const char * const old[] = { "a", "b", NULL };
	g_autofree char *problem = NULL;
	int at = -2;
	GFile *array[3];

	files = files_in (dir, old);
	array[0] = g_ptr_array_index (files, 0);
	array[1] = g_ptr_array_index (files, 1);
	array[2] = NULL;

	{
		const char * const empty[] = { "", "b", NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, empty, NULL, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 0);
		g_clear_pointer (&problem, g_free);
	}
	{
		const char * const dot[] = { "c", "..", NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, dot, NULL, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 1);
		g_clear_pointer (&problem, g_free);
	}
	{
		const char * const dot[] = { ".", "b", NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, dot, NULL, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 0);
		g_clear_pointer (&problem, g_free);
	}
	{
		const char * const slash[] = { "x/y", "b", NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, slash, NULL, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 0);
		g_clear_pointer (&problem, g_free);
	}
	{
		g_autofree char *long_name = g_strnfill (256, 'x');
		const char * const too_long[] = { "c", long_name, NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, too_long, NULL, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 1);
		g_clear_pointer (&problem, g_free);
	}
	{
		g_autofree char *long_name = g_strnfill (255, 'x');
		const char * const just_fits[] = { long_name, "c", NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, just_fits, NULL, &at);
		g_assert_null (problem);
		g_assert_cmpint (at, ==, -1);
	}
	{
		const char * const twice[] = { "c", "c", NULL };

		problem = nemo_rename_many_problem ((GFile * const *) array, old, twice, NULL, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 1);
		g_clear_pointer (&problem, g_free);
	}
	{
		/* the name "c" is taken by a file that is not being renamed */
		g_autoptr (GHashTable) taken = g_hash_table_new_full (g_str_hash, g_str_equal, g_free,
								      (GDestroyNotify) g_hash_table_unref);
		g_autoptr (GFile) folder = g_file_new_for_path (dir);
		g_autofree char *uri = g_file_get_uri (folder);
		GHashTable *set = g_hash_table_new_full (g_str_hash, g_str_equal, g_free, NULL);
		const char * const old_taken[] = { "a", "b", NULL };
		const char * const new_taken[] = { "c", "b", NULL };

		g_hash_table_add (set, g_strdup ("a"));
		g_hash_table_add (set, g_strdup ("b"));
		g_hash_table_add (set, g_strdup ("c"));
		g_hash_table_insert (taken, g_strdup (uri), set);

		/* a -> c, and c is held by no file of this batch */
		problem = nemo_rename_many_problem ((GFile * const *) array, old_taken, new_taken, taken, &at);
		g_assert_nonnull (problem);
		g_assert_cmpint (at, ==, 0);
		g_clear_pointer (&problem, g_free);

		/* a -> b and b -> a: each gives up the name the other takes */
		{
			const char * const chain_new[] = { "b", "a", NULL };

			problem = nemo_rename_many_problem ((GFile * const *) array, old_taken, chain_new, taken, &at);
			g_assert_null (problem);
			g_assert_cmpint (at, ==, -1);
		}

		/* a -> b, while b stays where it is: taken */
		{
			const char * const stays_new[] = { "b", "b", NULL };

			problem = nemo_rename_many_problem ((GFile * const *) array, old_taken, stays_new, taken, &at);
			g_assert_nonnull (problem);
			g_assert_cmpint (at, ==, 0);
			g_clear_pointer (&problem, g_free);
		}
	}
	remove_tree (dir);
}

static void
test_chain (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "1", "2", NULL };
	const char * const new_names[] = { "2", "3", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "1", "one");
	make_file (dir, "2", "two");

	g_assert_true (run_rename (files, strv_of (new_names), &run));
	g_assert_false (exists (dir, "1"));
	g_assert_cmpstr (contents_of (dir, "2"), ==, "one");
	g_assert_cmpstr (contents_of (dir, "3"), ==, "two");
	run_clear (&run);

	remove_tree (dir);
}

static void
test_swap (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "a", "b", NULL };
	const char * const new_names[] = { "b", "a", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "a", "AAA");
	make_file (dir, "b", "BBB");

	g_assert_true (run_rename (files, strv_of (new_names), &run));
	g_assert_cmpstr (contents_of (dir, "a"), ==, "BBB");
	g_assert_cmpstr (contents_of (dir, "b"), ==, "AAA");
	run_clear (&run);

	remove_tree (dir);
}

static void
test_ring_of_three (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "a", "b", "c", NULL };
	const char * const new_names[] = { "b", "c", "a", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "a", "A");
	make_file (dir, "b", "B");
	make_file (dir, "c", "C");

	g_assert_true (run_rename (files, strv_of (new_names), &run));
	g_assert_cmpstr (contents_of (dir, "a"), ==, "C");
	g_assert_cmpstr (contents_of (dir, "b"), ==, "A");
	g_assert_cmpstr (contents_of (dir, "c"), ==, "B");
	run_clear (&run);

	remove_tree (dir);
}

static void
test_letter_case (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "a.txt", NULL };
	const char * const new_names[] = { "A.TXT", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "a.txt", "case");

	g_assert_true (run_rename (files, strv_of (new_names), &run));
	g_assert_cmpstr (contents_of (dir, "A.TXT"), ==, "case");
	g_assert_false (exists (dir, "a.txt"));
	run_clear (&run);

	remove_tree (dir);
}

static void
test_target_exists (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "a", NULL };
	const char * const new_names[] = { "b", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "a", "from a");
	make_file (dir, "b", "from b");

	g_assert_false (run_rename (files, strv_of (new_names), &run));
	g_assert_error (run.error, G_IO_ERROR, G_IO_ERROR_EXISTS);
	g_assert_cmpstr (contents_of (dir, "a"), ==, "from a");
	g_assert_cmpstr (contents_of (dir, "b"), ==, "from b");
	run_clear (&run);

	remove_tree (dir);
}

static void
test_failure_puts_all_back (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "x", "y", "z", NULL };
	const char * const new_names[] = { "p", "q", "r", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "x", "X");
	make_file (dir, "y", "Y");
	make_file (dir, "z", "Z");
	/* "q" appears outside the batch's view, so only the rename finds it */
	make_file (dir, "q", "outside");

	g_assert_false (run_rename (files, strv_of (new_names), &run));
	g_assert_error (run.error, G_IO_ERROR, G_IO_ERROR_EXISTS);
	g_assert_nonnull (strstr (run.error->message, "Nothing was changed."));

	g_assert_cmpstr (contents_of (dir, "x"), ==, "X");
	g_assert_cmpstr (contents_of (dir, "y"), ==, "Y");
	g_assert_cmpstr (contents_of (dir, "z"), ==, "Z");
	g_assert_false (exists (dir, "p"));
	g_assert_false (exists (dir, "r"));
	g_assert_cmpstr (contents_of (dir, "q"), ==, "outside");
	run_clear (&run);

	remove_tree (dir);
}

static void
test_unchanged_left_alone (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "keep", "move", NULL };
	const char * const new_names[] = { "keep", "moved", NULL };
	g_autoptr (GPtrArray) files = files_in (dir, old);
	Run run = { 0 };

	make_file (dir, "keep", "K");
	make_file (dir, "move", "M");

	g_assert_true (run_rename (files, strv_of (new_names), &run));
	g_assert_cmpstr (contents_of (dir, "keep"), ==, "K");
	g_assert_cmpstr (contents_of (dir, "moved"), ==, "M");
	g_assert_cmpint (run.renamed->len, ==, 2);
	g_assert_true (g_file_equal (g_ptr_array_index (run.renamed, 0), g_ptr_array_index (files, 0)));
	run_clear (&run);

	remove_tree (dir);
}

static void
test_undo_and_redo (void)
{
	g_autofree char *dir = make_dir ();
	const char * const old[] = { "a", "b", NULL };
	const char * const new_names[] = { "x", "y", NULL };
	g_autoptr (GPtrArray) before = files_in (dir, old);
	g_autoptr (GPtrArray) after = NULL;
	Run run = { 0 };

	make_file (dir, "a", "AAA");
	make_file (dir, "b", "BBB");

	g_assert_true (run_rename (before, strv_of (new_names), &run));
	after = run.renamed;
	run.renamed = NULL;
	run_clear (&run);

	/* undo: the files now at x and y go back to a and b */
	{
		char **back = g_new0 (char *, 3);

		back[0] = g_file_get_basename (g_ptr_array_index (before, 0));
		back[1] = g_file_get_basename (g_ptr_array_index (before, 1));
		g_assert_true (run_rename (after, back, &run));
		g_assert_cmpstr (contents_of (dir, "a"), ==, "AAA");
		g_assert_cmpstr (contents_of (dir, "b"), ==, "BBB");
		g_assert_false (exists (dir, "x"));
		g_assert_false (exists (dir, "y"));
		run_clear (&run);
	}

	/* redo: a and b go back to x and y */
	{
		char **again = g_new0 (char *, 3);

		again[0] = g_strdup ("x");
		again[1] = g_strdup ("y");
		g_assert_true (run_rename (before, again, &run));
		g_assert_cmpstr (contents_of (dir, "x"), ==, "AAA");
		g_assert_cmpstr (contents_of (dir, "y"), ==, "BBB");
		g_assert_false (exists (dir, "a"));
		run_clear (&run);
	}

	remove_tree (dir);
}

int
main (int argc, char *argv[])
{
	g_test_init (&argc, &argv, NULL);

	g_test_add_func ("/rename-many/replace", test_replace);
	g_test_add_func ("/rename-many/number/digits", test_number_digits);
	g_test_add_func ("/rename-many/number", test_number);
	g_test_add_func ("/rename-many/problem/kinds", test_problem_kinds);
	g_test_add_func ("/rename-many/chain", test_chain);
	g_test_add_func ("/rename-many/swap", test_swap);
	g_test_add_func ("/rename-many/ring-of-three", test_ring_of_three);
	g_test_add_func ("/rename-many/letter-case", test_letter_case);
	g_test_add_func ("/rename-many/target-exists", test_target_exists);
	g_test_add_func ("/rename-many/failure-puts-all-back", test_failure_puts_all_back);
	g_test_add_func ("/rename-many/unchanged-left-alone", test_unchanged_left_alone);
	g_test_add_func ("/rename-many/undo-and-redo", test_undo_and_redo);

	return g_test_run ();
}

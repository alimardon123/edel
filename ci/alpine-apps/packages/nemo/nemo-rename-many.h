/* Renaming many files at once: the new names, what is wrong with them, and
 * the renames themselves, all or nothing, done in a thread.
 *
 * Arrays of names and files are NULL terminated, except where a count is
 * given by a parallel array. This file is part of Edel OS's build of Nemo,
 * under Nemo's own licence. */

#ifndef NEMO_RENAME_MANY_H
#define NEMO_RENAME_MANY_H

#include <gio/gio.h>
#include <glib.h>

G_BEGIN_DECLS

/* Every place FIND stands in each name becomes REPLACE. Letters must match
 * exactly. With an empty FIND the names stay as they are. Free with
 * g_strfreev. */
char **nemo_rename_many_replace (const char * const *names, const char *find, const char *replace);

/* "NAME 01.jpg": NAME, a space, the number, then the file's own extension.
 * The number has as many digits as the biggest one needs. FOLDERS has one
 * entry per name and a folder keeps no extension. With an empty NAME only the
 * number is used. Free with g_strfreev. */
char **nemo_rename_many_number (const char * const *names, const gboolean *folders, const char *name, guint first);

/* What is wrong with NEW_NAMES, or NULL. The sentence is for the person and
 * *AT gets the index of the first bad name (-1 when there is none). NAMES are
 * the files' real names. TAKEN maps a folder's uri to a GHashTable set of the
 * names in it, and may be NULL when the folders were not read. Free the
 * sentence with g_free. */
char *nemo_rename_many_problem (GFile * const *files, const char * const *names, const char * const *new_names, GHashTable *taken, int *at);

/* Renames each of FILES to the matching name in NEW_NAMES (which this takes
 * over). Files whose name does not change are left alone. Either all of them
 * are renamed or, when one fails, all are put back. */
void nemo_rename_many_async (GPtrArray *files, char **new_names, GCancellable *cancellable, GAsyncReadyCallback callback, gpointer user_data);

/* Ends the rename. On success RENAMED, when asked, gets the files where they
 * now are, in FILES' order, and the caller frees it. */
gboolean nemo_rename_many_finish (GAsyncResult *result, GPtrArray **renamed, GError **error);

G_END_DECLS

#endif /* NEMO_RENAME_MANY_H */

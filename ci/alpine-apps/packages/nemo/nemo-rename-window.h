/* The window that renames several files at once, with a preview of every new
 * name before anything is renamed.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#ifndef NEMO_RENAME_WINDOW_H
#define NEMO_RENAME_WINDOW_H

#include <gtk/gtk.h>
#include <glib.h>

G_BEGIN_DECLS

/* Opens the window for FILES (NemoFile, at least two) over PARENT. The list
 * is read at once, so the caller may free it when this returns. */
void nemo_rename_window_show (GtkWindow *parent, GList *files);

G_END_DECLS

#endif /* NEMO_RENAME_WINDOW_H */

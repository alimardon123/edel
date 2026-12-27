/* The windows of the archive actions: Extract here, Extract to and Compress.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#ifndef NEMO_ARCHIVE_WINDOW_H
#define NEMO_ARCHIVE_WINDOW_H

#include <glib.h>
#include <gtk/gtk.h>

G_BEGIN_DECLS

void nemo_archive_extract_here (GtkWindow *parent, GList *files, gboolean ask_where);
void nemo_archive_compress_ask (GtkWindow *parent, GList *files);

/* A tab has gone from LOCATION. When it was in an archive looked into like a
 * folder and no other tab is, GVfs closes the archive. */
void nemo_archive_left (GFile *location);

G_END_DECLS

#endif /* NEMO_ARCHIVE_WINDOW_H */

/* The parts of the window that Nemo has not: see nemo-parts.c. */
#ifndef NEMO_PARTS_H
#define NEMO_PARTS_H

#include <gtk/gtk.h>

#include "nemo-window.h"

/* the folder's name and what it holds, above the files, and the button that
 * opens /NewMenu */
GtkWidget *nemo_parts_heading_new (void);
void nemo_parts_heading_set_title (GtkWidget *heading, const char *title);
/* files that are shown; FALSE while they are still being read */
void nemo_parts_heading_set_count (GtkWidget *heading, guint folders, guint files, gboolean known);

/* the disk and the room left on it, at the foot of the side list */
GtkWidget *nemo_parts_disk_new (NemoWindow *window);

/* the round button that opens /MoreMenu */
GtkWidget *nemo_parts_more_button_new (void);

/* the plus after the last tab */
GtkWidget *nemo_parts_tab_button_new (void);

#endif

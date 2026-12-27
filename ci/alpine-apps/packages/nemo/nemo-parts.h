/* The parts of the window that Nemo has not: see nemo-parts.c. */
#ifndef NEMO_PARTS_H
#define NEMO_PARTS_H

#include <gtk/gtk.h>

#include "nemo-window.h"

/* the row above the files: new folder and file, cut, copy, paste, rename, to
 * the trash, and at its end how they are sorted */
GtkWidget *nemo_parts_tools_new (void);
/* the row does what ACTIONS, its folder's view's, do; again after a change */
void nemo_parts_tools_follow (GtkWidget *tools, GtkActionGroup *actions, gboolean sorts);

/* the small line under the files: what the folder holds and what is chosen */
GtkWidget *nemo_parts_foot_new (void);
/* files that are shown; FALSE while they are still being read */
void nemo_parts_foot_set_count (GtkWidget *foot, guint folders, guint files, gboolean known);
void nemo_parts_foot_set_chosen (GtkWidget *foot, const char *markup);

/* the disk and the room left on it, at the foot of the side list */
GtkWidget *nemo_parts_disk_new (NemoWindow *window);

/* the round button that hides the side list and shows it again, for TOOLBAR,
 * gone while it is very narrow */
GtkWidget *nemo_parts_side_button_new (GtkWidget *toolbar);

/* the round button that opens /MoreMenu */
GtkWidget *nemo_parts_more_button_new (void);

/* the plus after the last tab */
GtkWidget *nemo_parts_tab_button_new (void);

/* PANE's tabs, and between them and the files its toolbar */
GtkWidget *nemo_parts_tabs_new (NemoWindowPane *pane);
/* SLOT is a tab of PANE now: a new one, or one dragged from another window */
void nemo_parts_tab_joined (NemoWindowPane *pane, NemoWindowSlot *slot);
/* the toolbar under the tabs, if there are any, or above both sides of a
 * window split in two, which share it: after a side has come or gone */
void nemo_parts_place_toolbars (NemoWindow *window);

/* New tab and New window for TOOLBAR, gone while it is narrow */
GtkWidget *nemo_parts_window_buttons_new (GtkWidget *toolbar);

#endif

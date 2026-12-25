/* The desktop's colours, light or dark, followed while Nemo runs.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#ifndef NEMO_LOOK_H
#define NEMO_LOOK_H

#include <gtk/gtk.h>

/* Draws with the desktop's scheme, contrast and accent, as the settings
 * portal tells them, now and at each change of them. */
void nemo_look_follow (void);

/* Gives the rows of a right-click menu the desktop's icons. */
void nemo_look_menu (GtkWidget *menu);

#endif /* NEMO_LOOK_H */

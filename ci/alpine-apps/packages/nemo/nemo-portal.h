/* Opening files from inside a Flatpak sandbox, through the desktop's portal.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#ifndef NEMO_PORTAL_H
#define NEMO_PORTAL_H

#include <glib.h>

G_BEGIN_DECLS

/* Whether Nemo runs in a Flatpak sandbox, where it sees none of the
 * machine's apps and the portal opens files for it. */
gboolean nemo_portal_needed (void);

/* Asks the portal to open the file at @uri with the app the person's system
 * has for it, or, with @ask, with one the person picks. Returns FALSE, having
 * done nothing, where the portal is not needed or @uri is no file on a disk. */
gboolean nemo_portal_open (const char *uri, gboolean ask);

G_END_DECLS

#endif /* NEMO_PORTAL_H */

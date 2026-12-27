/* Compressing and extracting archives: the work, with no windows, so that it
 * can run in a worker thread.
 *
 * This file is part of Edel OS's build of Nemo, under Nemo's own licence. */

#ifndef NEMO_ARCHIVE_H
#define NEMO_ARCHIVE_H

#include <glib.h>
#include <gio/gio.h>

G_BEGIN_DECLS

typedef enum {
	NEMO_ARCHIVE_ZIP,
	NEMO_ARCHIVE_TAR_XZ,
	NEMO_ARCHIVE_7Z
} NemoArchiveKind;

/* Each callback is called in the worker thread. Any of them may be NULL. */
typedef struct {
	void  (*progress) (guint64 done, guint64 whole, gpointer data);
	/* NULL means the person gave up. Free the returned string with g_free. */
	char *(*password) (const char *name, gboolean again, gpointer data);
	gpointer data;
} NemoArchiveCalls;

gboolean nemo_archive_is            (const char *mime_type);
gboolean nemo_archive_has_folders   (const char *mime_type);

GFile   *nemo_archive_extract       (GFile *archive, GFile *folder,
				     const NemoArchiveCalls *calls,
				     GCancellable *cancellable, GError **error);

GFile   *nemo_archive_compress      (GList *files, GFile *folder, const char *name,
				     NemoArchiveKind kind, const char *password,
				     const NemoArchiveCalls *calls,
				     GCancellable *cancellable, GError **error);

const char *nemo_archive_extension  (NemoArchiveKind kind);

/* An archive as a folder to look into, which GVfs shows (archive://). */

/* the folder that shows what is in ARCHIVE, or NULL where GVfs cannot */
GFile   *nemo_archive_inside        (GFile *archive);
/* the archive that LOCATION is the top folder of, or NULL */
GFile   *nemo_archive_of            (GFile *location);
/* where one comes to going up from LOCATION, the top folder of an archive:
 * the folder the archive is in; NULL for any other place */
GFile   *nemo_archive_outside       (GFile *location);

G_END_DECLS

#endif /* NEMO_ARCHIVE_H */

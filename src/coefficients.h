// Lossless row cache for libjpeg's virtual coefficient arrays. Only the
// current sliding window is unpacked. No file backing or global state.
#include <stdlib.h>
#include <stdint.h>
extern int LZ4_compress_default(const char *, char *, int, int);
extern int LZ4_decompress_safe(const char *, char *, int, int);
extern int LZ4_compressBound(int);

struct packed_row { char *data; int length; };
struct plane {
    struct plane *next;
    struct packed_row *packed;
    JBLOCKARRAY view;
    char *window, *scratch;
    unsigned count, capacity, first, used;
    int bytes, bound, dirty;
};

static void release_planes(struct plane *p) {
    while (p) {
        struct plane *next = p->next;
        if (p->packed)
            for (unsigned i=0; i<p->count; i++) free(p->packed[i].data);
        free(p->packed); free(p->view); free(p->window); free(p->scratch);
        free(p);
        p = next;
    }
}

static jvirt_barray_ptr request_plane(j_common_ptr c, int pool, boolean zero,
                                     JDIMENSION width, JDIMENSION rows, JDIMENSION access) {
    (void)pool; (void)zero;
    struct plane *p = calloc(1, sizeof(*p));
    if (!p || !width || width>65536 || !access || access>128 || !rows) {
        free(p); fail(c); return NULL;
    }
    p->next = c->client_data;
    c->client_data = p;
    p->count = rows;
    p->capacity = access;
    p->bytes = width*sizeof(JBLOCK);
    p->bound = LZ4_compressBound(p->bytes);
    p->packed = calloc(rows,sizeof(*p->packed));
    p->view = calloc(access,sizeof(*p->view));
    p->window = malloc((size_t)access*p->bytes);
    p->scratch = malloc(p->bound);
    if (!p->packed || !p->view || !p->window || !p->scratch) fail(c);
    return (jvirt_barray_ptr)p;
}

static JBLOCKARRAY access_plane(j_common_ptr c, jvirt_barray_ptr handle,
                                JDIMENSION first, JDIMENSION n, boolean write) {
    struct plane *p = (struct plane *)handle;
    if (!n || n>p->capacity || first>=p->count || n>p->count-first) fail(c);
    if (first!=p->first || n!=p->used) {
        if (p->dirty) {
            for (unsigned i=0; i<p->used; ++i) {
                struct packed_row *r = &p->packed[p->first+i];
                int len = LZ4_compress_default((char *)p->view[i],p->scratch,p->bytes,p->bound);
                if (len<=0) fail(c);
                char *buf = realloc(r->data,len);
                if (!buf) fail(c);
                r->data = buf;
                r->length = len;
                memcpy(buf,p->scratch,len);
            }
        }
        p->first = first; p->used = n; p->dirty = 0;
        for (unsigned i=0; i<n; ++i) {
            struct packed_row *r = &p->packed[first+i];
            char *dest = p->window+(size_t)i*p->bytes;
            p->view[i] = (JBLOCKROW)dest;
            if (!r->data) memset(dest,0,p->bytes);
            else if (LZ4_decompress_safe(r->data,dest,r->length,p->bytes)!=p->bytes) fail(c);
        }
    }
    p->dirty |= write;
    return p->view;
}

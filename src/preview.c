#include <string.h>
// Keep libjpeg's longjmp error boundary entirely on the C side.
#include <stdio.h>
#include <setjmp.h>
#include <jpeglib.h>

extern void *imlib_create_image(int, int);
extern void imlib_context_set_image(void *);
extern unsigned int *imlib_image_get_data(void);
extern void imlib_image_put_back_data(unsigned int *);
extern void imlib_free_image_and_decache(void);

struct errors { struct jpeg_error_mgr base; jmp_buf jump; };
static void fail(j_common_ptr c) { longjmp(((struct errors *)c->err)->jump, 1); }
#include "coefficients.h"

static void *decode(struct jpeg_decompress_struct *c, FILE *file, int w, int h, int *original, const int *crop) {
    struct errors err;
    void *volatile img = NULL;
    unsigned int *volatile pixels = NULL;
    c->err = jpeg_std_error(&err.base);
    err.base.error_exit = fail;
    if (setjmp(err.jump)) {
        if (pixels) imlib_image_put_back_data(pixels);
        if (img) imlib_free_image_and_decache();
        return NULL;
    }
    jpeg_create_decompress(c);
    jpeg_stdio_src(c, file);
    jpeg_read_header(c, TRUE);
    // Leave unusual color conversions to Imlib2.
    if (c->jpeg_color_space != JCS_YCbCr) return NULL;
    original[0] = c->image_width;
    original[1] = c->image_height;
    int denom = crop ? crop[4] : 1;
    while (!crop && denom < 8 && (original[0] >= w*2*denom || original[1] >= h*2*denom))
        denom *= 2;
    if (!crop && denom == 1) return NULL;
    c->scale_num = 1;
    c->scale_denom = denom;
    c->out_color_space = JCS_EXT_BGRA;
    if (c->progressive_mode) {
        c->mem->request_virt_barray = request_plane;
        c->mem->access_virt_barray = access_plane;
    }
    jpeg_start_decompress(c);
    int cols = crop ? crop[2] : (int)c->output_width;
    int rows = crop ? crop[3] : (int)c->output_height;
    if (crop && (crop[0]+cols > (int)c->output_width || crop[1]+rows > (int)c->output_height)) return NULL;
    img = imlib_create_image(cols, rows);
    if (!img) return NULL;
    imlib_context_set_image(img);
    pixels = imlib_image_get_data();
    if (!pixels) fail((j_common_ptr)c);
    // Decode whole scanlines for correct chroma upsampling at crop boundaries.
    JSAMPARRAY tmp = crop ? (*c->mem->alloc_sarray)((j_common_ptr)c,
        JPOOL_IMAGE, c->output_width*4, 1) : NULL;
    if (crop && jpeg_skip_scanlines(c, crop[1]) != (unsigned)crop[1]) fail((j_common_ptr)c);
    for (int y=0; y<rows; ++y) {
        JSAMPROW dest = (JSAMPROW)(pixels + (size_t)y*cols);
        if (!jpeg_read_scanlines(c, crop ? tmp : &dest, 1)) fail((j_common_ptr)c);
        if (crop) memcpy(dest, tmp[0]+4*crop[0], cols*4);
    }
    if (!crop) jpeg_finish_decompress(c);
    imlib_image_put_back_data(pixels);
    return img;
}

#include <png.h>
#include <stdlib.h>
#ifdef __GLIBC__
#include <malloc.h>
#endif
#include <stdint.h>
extern void imlib_image_set_has_alpha(char);

struct sum { uint32_t r, g, b, a; };

// Adam7 needs accumulators across passes. Ordinary PNGs reuse a single row.
static void finish_row(unsigned *out, struct sum *line, int cols, int width, int step, int count, int alpha) {
    for (int i=0; i<cols; i++) {
        struct sum s = line[i];
        int n = count * (width-i*step < step ? width-i*step : step);
        if (!alpha) {
            out[i]=0xff000000u | (((s.r+n/2)/n)<<16) | (((s.g+n/2)/n)<<8) | ((s.b+n/2)/n);
            line[i]=(struct sum){0};
            continue;
        }
        uint32_t a = s.a;
        out[i] = a ? (((a+n/2)/n)<<24) | (((s.r+a/2)/a)<<16) |
            (((s.g+a/2)/a)<<8) | ((s.b+a/2)/a) : 0;
        line[i] = (struct sum){0};
    }
}

// A block contains at most 32*32 pixels, so alpha-weighted sums fit in u32.
static void *decode_png(FILE *file, int w, int h, int *original, const int *crop) {
    png_structp p = png_create_read_struct(PNG_LIBPNG_VER_STRING, NULL, NULL, NULL);
    if (!p) return NULL;
    png_infop info = png_create_info_struct(p);
    void *volatile img = NULL;
    unsigned int *volatile pixels = NULL;
    png_bytep volatile row = NULL;
    struct sum *volatile sums = NULL;
    if (!info || setjmp(png_jmpbuf(p))) goto error;
    png_init_io(p, file);
    png_read_info(p, info);
    int width = png_get_image_width(p, info), height = png_get_image_height(p, info);
    int adam = png_get_interlace_type(p, info) == PNG_INTERLACE_ADAM7;
    int step = crop ? crop[4] : 1;
    if (!crop && w > 0 && h > 0) {
        int fit = width/w > height/h ? width/w : height/h;
        if (fit > 1) step = fit > 32 ? 32 : fit;
    }
    if ((!crop && step == 1) || width > 65535 || height > 65535) goto error;
    original[0] = width;
    original[1] = height;
    int cols = (width+step-1)/step, rows = (height+step-1)/step;
    if (crop) {
        if (crop[0]+crop[2] > cols || crop[1]+crop[3] > rows) goto error;
        cols = crop[2]; rows = crop[3];
    }
    int ox = crop ? crop[0]*step : 0, oy = crop ? crop[1]*step : 0;
    int rw = width-ox < cols*step ? width-ox : cols*step;
    int rh = height-oy < rows*step ? height-oy : rows*step;
    int direct = step == 1;
    // Exact floor(x/step) for x < 65536 and step <= 32.
    uint64_t reciprocal = ((1ULL << 32) + step - 1) / step;
    int color = png_get_color_type(p, info);
    int alpha = (color & PNG_COLOR_MASK_ALPHA) || png_get_valid(p, info, PNG_INFO_tRNS);
    png_set_expand(p);
    png_set_strip_16(p);
    if (!(color & PNG_COLOR_MASK_COLOR)) png_set_gray_to_rgb(p);
    // Keep opaque inputs packed as RGB. Only the final drawable needs BGRA.
    int channels = alpha ? 4 : 3;
    png_read_update_info(p, info);
    if (png_get_rowbytes(p, info) != (size_t)width*channels) goto error;
    row = malloc(width*channels);
    if (!direct) sums = calloc((size_t)cols*(adam ? rows : 1), sizeof(*sums));
    if (!row || (!direct && !sums)) goto error;
    img = imlib_create_image(cols, rows);
    if (!img) goto error;
    imlib_context_set_image(img);
    imlib_image_set_has_alpha(alpha);
    pixels = imlib_image_get_data();
    if (!pixels) goto error;
    // Read packed pass rows directly. Each Adam7 sample contributes once.
    for (int pass=0; pass<(adam ? 7 : 1); ++pass) {
        int x0 = adam ? PNG_PASS_START_COL(pass) : 0;
        int y0 = adam ? PNG_PASS_START_ROW(pass) : 0;
        int dx = adam ? PNG_PASS_COL_OFFSET(pass) : 1;
        int dy = adam ? PNG_PASS_ROW_OFFSET(pass) : 1;
        if (x0 >= width) continue;
        for (int y=y0; y<height; y+=dy) {
            if (!adam && y>=oy+rh) break;
            png_read_row(p, row, NULL);
            if (y<oy || y>=oy+rh) continue;
            int local = y-oy;
            if (direct) {
                int skip = (ox+dx-1-x0)/dx;
                int start = x0+skip*dx;
                for (int x=start,k=channels*skip; x<ox+cols; x+=dx,k+=channels) {
                    png_bytep v = row+k;
                    pixels[(size_t)(y-crop[1])*cols+x-crop[0]] =
                        ((uint32_t)(alpha ? v[3] : 255)<<24) | (v[0]<<16) | (v[1]<<8) | v[2];
                }
                continue;
            }
            struct sum *line = sums + (adam ? (size_t)(local/step)*cols : 0);
            int skip = (ox+dx-1-x0)/dx;
            if (!alpha) {
                for (int x=x0+skip*dx-ox,k=3*skip; x<rw; x+=dx,k+=3) {
                    struct sum *s = &line[(x*reciprocal)>>32];
                    s->r += row[k]; s->g += row[k+1]; s->b += row[k+2];
                }
            } else for (int x=x0+skip*dx-ox,k=4*skip; x<rw; x+=dx,k+=4) {
                struct sum *s = &line[(x*reciprocal)>>32];
                png_bytep v = row+k;
                s->r += v[0]*v[3]; s->g += v[1]*v[3]; s->b += v[2]*v[3]; s->a += v[3];
            }
            if (!adam && ((local+1)%step==0 || local+1==rh))
                finish_row(pixels+(size_t)(local/step)*cols,line,cols,rw,step,local%step+1,alpha);
        }
    }
    if (!direct && adam) {
        for (int i=0; i<rows; ++i) {
            size_t pos = (size_t)i*cols;
            finish_row(pixels+pos,sums+pos,cols,rw,step,
                       rh-i*step < step ? rh-i*step : step,alpha);
        }
    }
    if (!crop || adam) png_read_end(p, NULL);
    imlib_image_put_back_data(pixels);
    goto done;
error:
    if (pixels) imlib_image_put_back_data(pixels);
    if (img) imlib_free_image_and_decache();
    img = NULL;
done:
    png_destroy_read_struct(&p, &info, NULL);
    free(row);
    free(sums);
#ifdef __GLIBC__
    // Drop large Adam7 work buffers even when glibc allocated them on the heap.
    if (img && adam && !direct) malloc_trim(0);
#endif
    return img;
}

void *preview(const char *path, int w, int h, int *original, const int *crop) {
    FILE *file = fopen(path, "rb");
    if (!file) return NULL;
    unsigned char sig[8];
    void *img = NULL;
    if (fread(sig, 1, 8, file) == 8 && !fseek(file, 0, SEEK_SET)) {
        if (!png_sig_cmp(sig, 0, 8)) {
            img = decode_png(file, w, h, original, crop);
        } else if (sig[0] == 255 && sig[1] == 216) {
            struct jpeg_decompress_struct c = {0};
            img = decode(&c, file, w, h, original, crop);
            int progressive = c.progressive_mode;
            release_planes(c.client_data);
            if (c.mem) jpeg_destroy_decompress(&c);
#ifdef __GLIBC__
            // Release temporary coefficient buffers retained by the allocator.
            if (progressive) malloc_trim(0);
#endif
        }
    }
    fclose(file);
    return img;
}

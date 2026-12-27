#include "jpeg-9f/jpeglib.h"
#include <png.h>
#include <setjmp.h>
#include <stdint.h>

static uint32_t gc;
static int depth;
static int left, top, dw, dh, iw, ih;
enum { LIMIT = 8192 };
static unsigned char row[4 * LIMIT], out[4 * LIMIT];

static int clamp(int a, int lo, int hi) {
  return a < lo ? lo : a > hi ? hi : a;
}
static int pos(int view, int len, int *offset) {
  int extra = len > view ? len - view : 0;
  *offset = clamp(*offset, -(extra + 1) / 2, extra / 2);
  return (view - len) / 2 + *offset;
}
static int batch, bx, by, bw;
static void send_rows(void) {
  if (batch)
    xcb_put_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, win, gc, bw, batch, bx, by, 0,
                  depth, 4 * bw * batch, out);
  batch = 0;
}
static void layout(int width, int height) {
  batch = 0;
  iw = width;
  ih = height;
  int a = rot % 2 ? ih : iw, b = rot % 2 ? iw : ih;
  longest = a > b ? a : b;
  scale = zoom;
  if (!zoom) {
    scale = 1;
    if (a > w)
      scale = (double)w / a;
    if (b * scale > h)
      scale = (double)h / b;
  }
  dw = clamp(a * scale + .5, 1, 262144);
  dh = clamp(b * scale + .5, 1, 262144);
  left = pos(w, dw, &x);
  top = pos(h, dh, &y);
  xcb_clear_area(c, 0, win, 0, 0, 0, 0);
}
// Each source scanline becomes a horizontal or vertical strip, clipped to the
// window.
static void emit(int line, int channels) {
  int vertical = rot & 1;
  int u = vertical ? top : left, v = vertical ? left : top;
  int a = vertical ? dh : dw, b = vertical ? dw : dh;
  int m = vertical ? h : w, n = vertical ? w : h;
  if (rot == 1 || rot == 2)
    line = ih - 1 - line;
  int start = clamp(v + (int64_t)line * b / ih, 0, n);
  int end = clamp(v + (int64_t)(line + 1) * b / ih, 0, n);
  if (start >= end)
    return;
  int l = clamp(u, 0, m), r = clamp(u + a, 0, m);
  int stride = 4 * (r - l);
  if (batch && (vertical || bx != l || bw != r - l || start != by + batch ||
                (batch + 1) * stride > sizeof out))
    send_rows();
  unsigned char *dst = out + batch * stride;
  for (int j = l; j < r; j++) {
    int src = ((int64_t)(j - u) * 2 + 1) * iw / (2 * a);
    if (rot >= 2)
      src = iw - 1 - src;
    unsigned char *p = row + channels * src, *q = dst + 4 * (j - l);
    if (channels == 3 || p[3] == 255) {
      q[0] = p[2];
      q[1] = p[1];
      q[2] = p[0];
      q[3] = 0;
      continue;
    }
    int alpha = channels == 4 ? p[3] : 255, bg = 22 * (255 - alpha) + 127;
    for (int k = 0; k < 3; k++)
      q[k] = (p[2 - k] * alpha + bg) / 255;
    q[3] = 0;
  }
  if (!vertical && end == start + 1) {
    if (!batch) {
      bx = l;
      by = start;
      bw = r - l;
    }
    batch++;
    return;
  }
  send_rows();
  for (int i = start; i < end; i++)
    xcb_put_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, win, gc, vertical ? 1 : r - l,
                  vertical ? r - l : 1, vertical ? i : l, vertical ? l : i, 0,
                  depth, 4 * (r - l), dst);
}
static int readpng(FILE *f) {
  png_structp p =
      png_create_read_struct(PNG_LIBPNG_VER_STRING, NULL, NULL, NULL);
  if (!p)
    return 0;
  png_infop info = png_create_info_struct(p);
  if (!info || setjmp(png_jmpbuf(p))) {
    png_destroy_read_struct(&p, &info, NULL);
    return 0;
  }
  png_set_user_limits(p, LIMIT, 65535);
  png_set_chunk_malloc_max(p, 32768);
  png_set_keep_unknown_chunks(p, PNG_HANDLE_CHUNK_NEVER, NULL, 0);
  png_init_io(p, f);
  png_read_info(p, info);
  if (png_get_interlace_type(p, info))
    png_error(p, "Adam7");
  int type = png_get_color_type(p, info);
  png_set_expand(p);
  png_set_strip_16(p);
  if (type == 0 || type == 4)
    png_set_gray_to_rgb(p);
  if (!(type & PNG_COLOR_MASK_ALPHA) && !png_get_valid(p, info, PNG_INFO_tRNS))
    png_set_add_alpha(p, 255, PNG_FILLER_AFTER);
  png_read_update_info(p, info);
  layout(png_get_image_width(p, info), png_get_image_height(p, info));
  if (png_get_rowbytes(p, info) != 4u * iw)
    png_error(p, "RGBA");
  for (int i = 0; i < ih; i++) {
    png_read_row(p, row, NULL);
    emit(i, 4);
  }
  png_destroy_read_struct(&p, &info, NULL);
  return 1;
}
static jmp_buf escape;
static void fail(j_common_ptr j) { longjmp(escape, 1); }
static int readjpg(FILE *f) {
  static struct jpeg_decompress_struct j;
  struct jpeg_error_mgr err;
  j.err = jpeg_std_error(&err);
  err.error_exit = fail;
  if (setjmp(escape)) {
    jpeg_destroy_decompress(&j);
    return 0;
  }
  jpeg_create_decompress(&j);
  jpeg_stdio_src(&j, f);
  jpeg_read_header(&j, TRUE);
  if (jpeg_has_multiple_scans(&j) || j.image_width > LIMIT ||
      j.num_components > 3)
    fail((j_common_ptr)&j);
  j.out_color_space = JCS_RGB;
  j.do_fancy_upsampling = FALSE;
  layout(j.image_width, j.image_height);
  j.scale_num = 1;
  j.scale_denom = scale <= 0.125 ? 8 : scale <= 0.25 ? 4 : scale <= 0.5 ? 2 : 1;
  jpeg_start_decompress(&j);
  iw = j.output_width;
  ih = j.output_height;
  JSAMPROW ptr = row;
  for (int i = 0; i < ih; i++) {
    jpeg_read_scanlines(&j, &ptr, 1);
    emit(i, 3);
  }
  jpeg_finish_decompress(&j);
  jpeg_destroy_decompress(&j);
  return 1;
}
static int draw(char *path, int index, int count) {
  FILE *f = fopen(path, "rb");
  if (!f)
    return 0;
  int sig = fgetc(f);
  rewind(f);
  int ok = sig == 137 ? readpng(f) : sig == 255 ? readjpg(f) : 0;
  fclose(f);
  if (!ok) {
    fprintf(stderr, "Formato ou dimensão incompatível: %s\n", path);
    return 0;
  }
  send_rows();
  char title[512];
  char *base = strrchr(path, '/');
  snprintf(title, sizeof title, "NitroView KB [%d/%d] %s %d%%", index, count,
           base ? base + 1 : path, (int)(scale * 100 + .5));
  xcb_change_property(c, 0, win, XCB_ATOM_WM_NAME, XCB_ATOM_STRING, 8,
                      strlen(title), title);
  xcb_flush(c);
  return 1;
}

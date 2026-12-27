// cc -Os codecs.c -o nitroview-codecs -lwebp -lgif -ljpeg
// Linux: anonymous files carry RGBA rows across exec, never image data on argv.
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/wait.h>
#include <fcntl.h>
#include <limits.h>

// Prefer an unnamed, reclaimable file on the cache filesystem. On many
// desktops /tmp is tmpfs, which keeps even cold image rows in memory.
static FILE *scratch_rows(void) {
    const char *cache = getenv("XDG_CACHE_HOME");
    char path[PATH_MAX];
    if (!cache || cache[0] != '/') {
        const char *home = getenv("HOME");
        if (!home || home[0] != '/' ||
            snprintf(path, sizeof path, "%s/.cache", home) >= (int)sizeof path)
            return tmpfile();
        cache = path;
    }
    int fd = open(cache, O_TMPFILE | O_RDWR | O_CLOEXEC, 0600);
    if (fd < 0) return tmpfile();
    FILE *file = fdopen(fd, "w+b");
    if (!file) close(fd);
    return file;
}
#include <setjmp.h>
#include <stdint.h>
#include <sys/stat.h>
#include <sys/mman.h>
#include <webp/decode.h>
#include <gif_lib.h>
#include <jpeglib.h>
static uint8_t row[8192*4];
static int begin(int fd,int w,int h){
    if(w<1||w>8192||h<1||h>65000||(long)w*h>100000000)return 0;
    uint32_t head[]={0x3152564e,w,h};
    return write(fd,head,12)==12 && ftruncate(fd,12+(off_t)w*h*4)==0;
}
static int webp(FILE *f,int out){
    uint8_t header[64];
    int w,h;
    size_t n=fread(header,1,sizeof header,f);
    if(!WebPGetInfo(header,n,&w,&h)||!begin(out,w,h))return 0;
    rewind(f);
    size_t size=(size_t)w*h*4;
    uint8_t *map=mmap(NULL,size+12,PROT_READ|PROT_WRITE,MAP_SHARED,out,0);
    if(map==MAP_FAILED)return 0;
    WebPIDecoder *dec=WebPINewRGB(MODE_RGBA,map+12,size,w*4);
    int ok=0;
    if(dec){
        size_t released=0;
        struct stat st;
        size_t chunk=64;
        if(!fstat(fileno(f),&st))chunk=st.st_size<2048?8:st.st_size>524288?512:32;
        while((n=fread(row,1,chunk,f))!=0){
            VP8StatusCode r=WebPIAppend(dec,row,n);
            if(r==VP8_STATUS_OK){ok=1;break;}
            if(r!=VP8_STATUS_SUSPENDED)break;
            int y=0;
            if(WebPIDecGetRGB(dec,&y,NULL,NULL,NULL)&&y>0){
                size_t end=((size_t)y*w*4+12)&~4095UL;
                if(end>released){
                    madvise(map+released,end-released,MADV_DONTNEED);
                    released=end;
                }
            }
        }
        WebPIDelete(dec);
    }
    munmap(map,size+12);return ok;
}
static int gif(FILE *f,int out){
    int fd=dup(fileno(f)),err=0;
    if(fd<0)return 0;
    GifFileType *g=DGifOpenFileHandle(fd,&err);
    if(!g){close(fd);return 0;}
    int ok=0,transparent=-1;
    GifRecordType type;
    while(DGifGetRecordType(g,&type)==GIF_OK && type!=TERMINATE_RECORD_TYPE){
        if(type==EXTENSION_RECORD_TYPE){
            GifByteType *bytes;
            int code;
            if(DGifGetExtension(g,&code,&bytes)!=GIF_OK)break;
            if(code==GRAPHICS_EXT_FUNC_CODE&&bytes&&bytes[0]>=4&&(bytes[1]&1))
                transparent=bytes[4];
            while(bytes)if(DGifGetExtensionNext(g,&bytes)!=GIF_OK)goto done;
        }
        if(type!=IMAGE_DESC_RECORD_TYPE)continue;
        if(DGifGetImageDesc(g)!=GIF_OK)break;
        GifImageDesc im=g->Image;
        ColorMapObject *pal=im.ColorMap?im.ColorMap:g->SColorMap;
        if(!pal || im.Width+im.Left>g->SWidth || im.Height+im.Top>g->SHeight ||
           !begin(out,g->SWidth,g->SHeight))break;
        const int first[]={0,4,2,1},step[]={8,8,4,2};
        for(int pass=0;pass<(im.Interlace?4:1);pass++){
            for(int y=first[pass];y<im.Height;y+=im.Interlace?step[pass]:1){
                if(DGifGetLine(g,row,im.Width)!=GIF_OK)goto done;
                for(int x=im.Width-1;x>=0;x--){
                    int k=row[x];
                    if(k>=pal->ColorCount)goto done;
                    GifColorType c=pal->Colors[k];
                    row[4*x]=c.Red;row[4*x+1]=c.Green;row[4*x+2]=c.Blue;
                    row[4*x+3]=k==transparent?0:255;
                }
                int len=im.Width*4;
                if(pwrite(out,row,len,12+4*((off_t)(y+im.Top)*g->SWidth+im.Left))!=len)goto done;
            }
        }
        ok=1;break;
    }
done:
    DGifCloseFile(g,&err);return ok;
}
static jmp_buf failed;
static void error_jpeg(j_common_ptr c){(void)c;longjmp(failed,1);}
// Progressive JPEG scans revisit the same coefficient rows many times.
// Give libjpeg a bounded window per component and a private backing file.
typedef struct {
    FILE *file;
    JBLOCKARRAY window;
    JDIMENSION height, max_rows, first, count;
    size_t stride;
    int dirty;
} Coefficients;
static Coefficients planes[MAX_COMPONENTS];
static int used_planes;
static void free_planes(void){
    while(used_planes){
        Coefficients *p=&planes[--used_planes];
        if(p->file)fclose(p->file);
        *p=(Coefficients){0};
    }
}
static jvirt_barray_ptr request_blocks(j_common_ptr c,int pool,boolean zero,
        JDIMENSION width,JDIMENSION height,JDIMENSION max_rows){
    (void)zero;
    if(used_planes==MAX_COMPONENTS || !width || !height || width>2048 ||
       height>16384 || !max_rows || max_rows>32)longjmp(failed,1);
    Coefficients *p=&planes[used_planes++];
    p->stride=(size_t)width*sizeof(JBLOCK);
    p->height=height;
    p->max_rows=max_rows;
    p->file=scratch_rows();
    if(!p->file || ftruncate(fileno(p->file),(off_t)height*p->stride))longjmp(failed,1);
    p->window=c->mem->alloc_barray(c,pool,width,max_rows);
    return (jvirt_barray_ptr)p;
}
static JBLOCKARRAY block_rows(j_common_ptr c,jvirt_barray_ptr opaque,
        JDIMENSION start,JDIMENSION count,boolean writing){
    (void)c;
    Coefficients *p=(Coefficients*)opaque;
    if(start>=p->height || !count || count>p->max_rows ||
       count>p->height-start)longjmp(failed,1);
    int fd=fileno(p->file);
    if(start!=p->first || count!=p->count){
        if(p->dirty){
            for(JDIMENSION i=0;i<p->count;i++)
                if(pwrite(fd,p->window[i],p->stride,(off_t)(p->first+i)*p->stride)
                   !=(ssize_t)p->stride)longjmp(failed,1);
        }
        for(JDIMENSION i=0;i<count;i++)
            if(pread(fd,p->window[i],p->stride,(off_t)(start+i)*p->stride)
               !=(ssize_t)p->stride)longjmp(failed,1);
        p->dirty=0;
        p->first=start;
        p->count=count;
    }
    if(writing)p->dirty=1;
    return p->window;
}
static int jpeg(FILE *f,int out){
    static struct jpeg_decompress_struct d;
    struct jpeg_error_mgr errors;
    d.err=jpeg_std_error(&errors);errors.error_exit=error_jpeg;
    if(setjmp(failed)){jpeg_destroy_decompress(&d);free_planes();return 0;}
    jpeg_create_decompress(&d);
    jpeg_stdio_src(&d,f);
    jpeg_read_header(&d,TRUE);
    if(!begin(out,d.image_width,d.image_height))goto bad;
    d.out_color_space=JCS_EXT_RGBA;
    d.mem->request_virt_barray=request_blocks;
    d.mem->access_virt_barray=block_rows;
    jpeg_start_decompress(&d);
    while(d.output_scanline<d.output_height){
        JSAMPROW data=row;
        int bytes=d.output_width*4;
        if(jpeg_read_scanlines(&d,&data,1)!=1||write(out,row,bytes)!=bytes)goto bad;
    }
    jpeg_finish_decompress(&d);
    jpeg_destroy_decompress(&d);free_planes();
    return 1;
bad:
    jpeg_destroy_decompress(&d);free_planes();
    return 0;
}
static char names[256][40];
static char *args[2050];
int main(int argc,char **argv){
    char path[PATH_MAX];
    char *home=getenv("HOME");
    if(!home||argc>2049)return 1;
    int handles[256],used=0;
    char selected[PATH_MAX], *choice[]={argv[0],selected,NULL};
    if(argc<2){
        if(snprintf(path,sizeof path,"%s/.local/bin/nitro-dialog",home)>=(int)sizeof path || access(path,X_OK))goto legacy;
        int fds[2];
        if(pipe(fds))return 1;
        pid_t pid=fork();
        if(pid<0)return 1;
        if(!pid){
            close(fds[0]);
            if(dup2(fds[1],1)<0)_exit(1);
            close(fds[1]);
            execl(path,path,"--getopenfilename",home,"*.png *.jpg *.jpeg *.gif *.bmp *.webp *.tiff *.tif *.svg",NULL);
            _exit(1);
        }
        close(fds[1]);
        FILE *stream=fdopen(fds[0],"r");
        if(!stream)return 1;
        char *line=fgets(selected,sizeof selected,stream);
        fclose(stream);
        int status;
        if(waitpid(pid,&status,0)!=pid || status || !line)return 0;
        selected[strcspn(selected,"\n")]=0;
        argv=choice;argc=2;
    }
    for(int i=1;i<argc;i++){
        struct stat st;
        if(stat(argv[i],&st)||!S_ISREG(st.st_mode))goto legacy;
        FILE *f=fopen(argv[i],"rb");
        if(!f)goto legacy;
        unsigned char sig[4096];
        size_t n=fread(sig,1,sizeof sig,f);
        rewind(f);
        int isjpeg=n>2&&sig[0]==255&&sig[1]==216;
        if((n>=29&&!memcmp(sig,"\x89PNG",4)&&!sig[28])||
           (isjpeg&&memmem(sig,n,"\xff\xc0",2)&&!memmem(sig,n,"\xff\xc2",2))){
            args[i]=argv[i];fclose(f);continue;
        }
        if(used==256){fclose(f);goto legacy;}
        FILE *tmp=scratch_rows();
        if(!tmp){fclose(f);goto legacy;}
        int fd=fileno(tmp),ok=0;
        if(n>=12&&!memcmp(sig,"RIFF",4)&&!memcmp(sig+8,"WEBP",4))ok=webp(f,fd);
        else if(n>=6&&!memcmp(sig,"GIF8",4))ok=gif(f,fd);
        else if(isjpeg&&!memmem(sig,n,"Exif",4))ok=jpeg(f,fd);
        fclose(f);
        if(!ok||fcntl(fd,F_SETFD,0)<0){fclose(tmp);goto legacy;}
        handles[used]=fd;
        snprintf(names[used],40,"/proc/self/fd/%d",fd);
        args[i]=names[used++];
    }
    if(snprintf(path,sizeof path,"%s/.local/bin/nitroview",home)>=(int)sizeof path)return 1;
    args[0]=path;
    setenv("NITROVIEW_DECODED","1",1);
    execv(path,args);
legacy:
    for(int i=0;i<used;i++)close(handles[i]);
    if(snprintf(path,sizeof path,"%s/.local/bin/nitroview-plus",home)>=(int)sizeof path)return 1;
    argv[0]=path;
    execv(path,argv);
    return 1;
}

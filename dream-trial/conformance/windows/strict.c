#include <windows.h>
#include <winternl.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
#define E __declspec(dllexport)
#define BASE_ONLY_READ 1
#define BASE_FOLDER 0x10
#define DENIED ((NTSTATUS)0xC0000022)
#define SHARING ((NTSTATUS)0xC0000043)
#define CANNOT_DELETE ((NTSTATUS)0xC0000121)
#define COLLISION ((NTSTATUS)0xC0000035)
NTSTATUS NTAPI NtSetInformationFile(HANDLE,PIO_STATUS_BLOCK,PVOID,ULONG,FILE_INFORMATION_CLASS);
NTSTATUS NTAPI NtQueryAttributesFile(const OBJECT_ATTRIBUTES*,void*);
typedef long long L8;
static L8 sc(L8 n,L8 a,L8 b,L8 c,L8 d){L8 r;register L8 r10 __asm__("r10")=d;__asm__ volatile("syscall":"=a"(r):"a"(n),"D"(a),"S"(b),"d"(c),"r"(r10):"rcx","r11","memory");return r;}
static int number(const char*name){static char t[32];DWORD n=GetEnvironmentVariableA(name,t,32);return n&&n<32?atoi(t):0;}
static void note(const char*what,const char*a,const char*b){char p[600];DWORD n=GetEnvironmentVariableA("STRICT_LOG",p,600);if(!n||n>=600)return;if(!strncmp(p,"Z:",2))memmove(p,p+2,strlen(p+2)+1);
 char line[9000];int k=snprintf(line,sizeof line,"%lu %s %s | %s\n",GetCurrentProcessId(),what,a,b);L8 f=sc(2,(L8)p,02101,0644,0);if(f>=0){sc(1,f,(L8)line,k,0);sc(3,f,0,0,0);}}
static int unix_of(const WCHAR*w,int n,char*o,int room){
 if(n>=4&&w[0]=='\\'&&w[1]=='?'&&w[2]=='?'&&w[3]=='\\'){w+=4;n-=4;}
 if(n<3||(w[0]!='Z'&&w[0]!='z')||w[1]!=':')return 0;
 w+=2;n-=2;int k=WideCharToMultiByte(CP_UTF8,0,w,n,o,room-1,0,0);if(k<=0)return 0;o[k]=0;for(int i=0;i<k;i++)if(o[i]=='\\')o[i]='/';while(k>1&&o[k-1]=='/')o[--k]=0;return k;}
static int path_of(HANDLE h,char*o,int room){WCHAR w[4096];DWORD n=GetFinalPathNameByHandleW(h,w,4096,0);if(!n||n>=4096)return 0;if(n>4&&w[0]=='\\'&&w[2]=='?')return unix_of(w+4,n-4,o,room);return unix_of(w,n,o,room);}
static int below(const char*folder,char*found){
 int server=number("STRICT_SERVER");if(!server)return 0;char p[64];snprintf(p,64,"/proc/%d/fd",server);L8 d=sc(2,(L8)p,0200000,0,0);if(d<0)return 0;
 char buf[8192];int k=strlen(folder),hit=0;for(;;){L8 n=sc(217,d,(L8)buf,8192,0);if(n<=0)break;for(L8 at=0;at<n&&!hit;){unsigned short len=*(unsigned short*)(buf+at+16);char*name=buf+at+19;
  if(name[0]!='.'){char q[96],t[4200];snprintf(q,96,"%s/%s",p,name);L8 m=sc(89,(L8)q,(L8)t,4199,0);if(m>k){t[m]=0;if(!memcmp(t,folder,k)&&t[k]=='/'&&!(m>10&&!strcmp(t+m-10," (deleted)"))){strcpy(found,t);hit=1;}}}at+=len;}if(hit)break;}
 sc(3,d,0,0,0);return hit;}
static L8 age(const char*path){L8 st[18];if(sc(4,(L8)path,(L8)st,0,0)<0)return 1<<30;struct{L8 s,n;}now;sc(228,0,(L8)&now,0,0);return (now.s-st[11])*1000+(now.n-st[12])/1000000;}
static int is_folder(const char*path){L8 st[18];if(sc(4,(L8)path,(L8)st,0,0)<0)return 0;return (((unsigned*)st)[6]&0170000)==0040000;}
static int held(const char*path,int deep){int ms=number("STRICT_SCANNER");if(!ms)return 0;if(!is_folder(path))return age(path)<ms;if(!deep)return 0;
 L8 d=sc(2,(L8)path,0200000,0,0);if(d<0)return 0;char buf[8192];int hit=0;for(;;){L8 n=sc(217,d,(L8)buf,8192,0);if(n<=0)break;for(L8 at=0;at<n;){unsigned short len=*(unsigned short*)(buf+at+16);char*name=buf+at+19;if(strcmp(name,".")&&strcmp(name,"..")){char q[4400];snprintf(q,4400,"%s/%s",path,name);if(held(q,1))hit=1;}at+=len;}}sc(3,d,0,0,0);return hit;}
static ULONG attributes_at(const OBJECT_ATTRIBUTES*a){FILE_BASIC_INFORMATION b;return NtQueryAttributesFile(a,&b)>=0?b.FileAttributes:0xffffffff;}
static int target_path(HANDLE root,const WCHAR*w,int n,char*o,int room){if(!root)return unix_of(w,n,o,room);int k=path_of(root,o,room);if(!k)return 0;o[k++]='/';int m=WideCharToMultiByte(CP_UTF8,0,w,n,o+k,room-k-1,0,0);o[k+m]=0;for(int i=k;i<k+m;i++)if(o[i]=='\\')o[i]='/';return k+m;}
static ULONG rights(HANDLE);static int refuse(const char*,HANDLE);
E NTSTATUS strict_set(HANDLE h,PIO_STATUS_BLOCK io,void*at,ULONG size,int c){
 char a[4300]="",b[4300]="",f[4300]="";ULONG need=c==4?0x100:c==10||c==65||c==13||c==64?0x10000:c==19||c==20?2:0;
 if(need&&!(rights(h)&need)){refuse("SET-DENIED-right",h);return DENIED;}
 if(c==10||c==65||c==11||c==72){ULONG flags=c==10||c==11?*(BYTE*)at:*(ULONG*)at;HANDLE root=*(HANDLE*)((char*)at+8);ULONG n=*(ULONG*)((char*)at+16)/2;WCHAR*w=(WCHAR*)((char*)at+20);
  int known=path_of(h,a,4300),to=target_path(root,w,n,b,4300);
  int moves=c==10||c==65;
  if(known&&moves&&is_folder(a)){if(below(a,f)){note("RENAME-DENIED-open-below",a,f);return DENIED;}if(held(a,1)){note("RENAME-DENIED-scanner",a,b);return DENIED;}}
  if(to){UNICODE_STRING u={n*2,n*2,w};OBJECT_ATTRIBUTES o={48,root,&u,0x40,0,0};ULONG x=attributes_at(&o);
   if(x!=0xffffffff&&strcmp(a,b)){if(!(flags&1))return COLLISION;if(x&BASE_FOLDER){note("RENAME-DENIED-folder-there",a,b);return DENIED;}if((x&BASE_ONLY_READ)&&!((c==65||c==72)&&(flags&0x40))){note("RENAME-DENIED-only-read",a,b);return DENIED;}if(held(b,0)){note("RENAME-DENIED-target-scanner",a,b);return DENIED;}}}}
 if(c==13||c==64){ULONG flags=c==13?*(BYTE*)at:*(ULONG*)at;if(flags&1){FILE_BASIC_INFORMATION x;IO_STATUS_BLOCK i;path_of(h,a,4300);
  if(NtQueryInformationFile(h,&i,&x,sizeof x,4)>=0&&(x.FileAttributes&BASE_ONLY_READ)&&!(c==64&&(flags&0x10))){note("DELETE-DENIED-only-read",a,"");return CANNOT_DELETE;}
  if(c==13)note("OLD-DELETE",a,"");}}
 NTSTATUS r=NtSetInformationFile(h,io,at,size,c);if(r<0&&a[0])note("SET-FAILED",a,b);return r;}
E NTSTATUS strict_create(PHANDLE h,ACCESS_MASK access,POBJECT_ATTRIBUTES o,PIO_STATUS_BLOCK io,PLARGE_INTEGER all,ULONG attributes,ULONG share,ULONG how,ULONG options,void*ea,ULONG eas){
 char a[4300]="";int known=o->ObjectName?target_path(o->RootDirectory,o->ObjectName->Buffer,o->ObjectName->Length/2,a,4300):0;
 if(known&&(access&0x50000116||access&0x10000)){ULONG x=attributes_at(o);if(x!=0xffffffff&&!(x&BASE_FOLDER)){
   if((x&BASE_ONLY_READ)&&((access&0x50000006)||how==0||how==4||how==5)&&how!=2){note("OPEN-DENIED-only-read",a,"");return DENIED;}
   if((access&0x10000)&&held(a,0)){note("OPEN-SHARING-scanner",a,"");return SHARING;}}}
 NTSTATUS r=NtCreateFile(h,access,o,io,all,attributes,share,how,options,ea,eas);
 if(r==SHARING)note("OPEN-SHARING",a,"");return r;}
static ULONG rights(HANDLE h){IO_STATUS_BLOCK i;ACCESS_MASK a=0;return NtQueryInformationFile(h,&i,&a,4,8)>=0?a:0xffffffff;}
static int refuse(const char*what,HANDLE h){char a[4300]="";path_of(h,a,4300);note(what,a,"");SetLastError(5);return 0;}
static int WINAPI strict_flush(HANDLE h){if(!(rights(h)&6))return refuse("FLUSH-DENIED",h);return FlushFileBuffers(h);}
static int WINAPI strict_lock(HANDLE h,DWORD f,DWORD r,DWORD lo,DWORD hi,LPOVERLAPPED o){if(!(rights(h)&3))return refuse("LOCK-DENIED",h);if(o&&o->OffsetHigh<0x40000000)refuse("LOCK-OVER-DATA",h);return LockFileEx(h,f,r,lo,hi,o);}
static int WINAPI strict_info(HANDLE h,int c,void*at,DWORD n){if((c==6||c==5)&&!(rights(h)&2))return refuse("CUT-DENIED",h);return SetFileInformationByHandle(h,c,at,n);}
E NTSTATUS steady_volume(HANDLE h,PIO_STATUS_BLOCK io,void*at,ULONG size,int c){NTSTATUS r=NtQueryVolumeInformationFile(h,io,at,size,c);if(c!=1||size<24)return r;if(r<0){memset(at,0,24);r=0;}((ULONG*)at)[2]=0x51ab1e;return r;}
E void strict_ready(void){char*b=(char*)GetModuleHandleW(0);IMAGE_NT_HEADERS*n=(void*)(b+((IMAGE_DOS_HEADER*)b)->e_lfanew);IMAGE_IMPORT_DESCRIPTOR*d=(void*)(b+n->OptionalHeader.DataDirectory[1].VirtualAddress);
 for(;d->Name;d++){if(_stricmp(b+d->Name,"kernel32.dll"))continue;IMAGE_THUNK_DATA*o=(void*)(b+(d->OriginalFirstThunk?d->OriginalFirstThunk:d->FirstThunk)),*f=(void*)(b+d->FirstThunk);
  for(;o->u1.AddressOfData;o++,f++){char*name=b+o->u1.AddressOfData+2;void*with=!strcmp(name,"FlushFileBuffers")?(void*)strict_flush:!strcmp(name,"LockFileEx")?(void*)strict_lock:!strcmp(name,"SetFileInformationByHandle")?(void*)strict_info:0;
   if(with){DWORD was;VirtualProtect(f,8,PAGE_READWRITE,&was);f->u1.Function=(ULONG_PTR)with;VirtualProtect(f,8,was,&was);}}}}

typedef long long L; typedef unsigned int U;
extern long real_query(void*,void*,void*,unsigned long,int);
__declspec(dllexport) long NtQueryInformationByName(void*a,void*b,void*c,unsigned long d,int e){return (long)0xC0000003;}
__declspec(dllimport) long NtQueryInformationFile(void*,void*,void*,unsigned long,int);
__declspec(dllexport) long shim_query(void*h,void*io,void*out,unsigned long n,int c){
  if(c!=68) return NtQueryInformationFile(h,io,out,n,c);
  L *o=out; struct {L t[4];U a;U p;} b={0}; struct {L al,eof;U links;unsigned char d,dir;} s={0}; L id=0; U tag[2]={0,0};
  long r=NtQueryInformationFile(h,io,&b,40,4); if(r<0) return r;
  r=NtQueryInformationFile(h,io,&s,24,5); if(r<0) return r;
  NtQueryInformationFile(h,io,&id,8,6); NtQueryInformationFile(h,io,tag,8,35);
  o[0]=id;o[1]=b.t[0];o[2]=b.t[1];o[3]=b.t[2];o[4]=b.t[3];o[5]=s.al;o[6]=s.eof;((U*)out)[14]=b.a;((U*)out)[15]=tag[1];((U*)out)[16]=s.links;((U*)out)[17]=0x1f01ff;
  return 0;
}
extern void strict_ready(void);int __stdcall DllMain(void*a,unsigned b,void*c){if(b==1)strict_ready();return 1;}
typedef struct {void*wait;void*port,*key,*ctx;long st;unsigned long long inf;volatile long state;} P;
#define K __declspec(dllimport)
K int __stdcall RegisterWaitForSingleObject(void**,void*,void(__stdcall*)(void*,unsigned char),void*,unsigned long,unsigned long);
K int __stdcall UnregisterWaitEx(void*,void*); K void*__stdcall HeapAlloc(void*,unsigned long,unsigned long long); K void*__stdcall GetProcessHeap(void);
K long NtSetIoCompletion(void*,void*,void*,long,unsigned long long);
static void __stdcall fired(void*x,unsigned char t){P*p=x; if(__sync_bool_compare_and_swap(&p->state,1,2)) NtSetIoCompletion(p->port,p->key,p->ctx,p->st,p->inf);}
__declspec(dllexport) long shim_new(void**o,unsigned a,void*b){P*p=HeapAlloc(GetProcessHeap(),8,sizeof(P)+64);*o=p;return p?0:(long)0xC0000017;}
__declspec(dllexport) long shim_tie(void*k,void*port,void*h,void*key,void*ctx,long st,unsigned long long inf,unsigned char*al){P*p=k; if(p->wait){UnregisterWaitEx(p->wait,0);p->wait=0;}
 P*q=p; q->port=port;q->key=key;q->ctx=ctx;q->st=st;q->inf=inf;q->state=1; if(al)*al=0; return RegisterWaitForSingleObject(&q->wait,h,fired,q,0xffffffff,8)?0:(long)0xC0000001;}
__declspec(dllexport) long shim_untie(void*k,unsigned char r){P*p=k; int was=__sync_bool_compare_and_swap(&p->state,1,0); if(p->wait){UnregisterWaitEx(p->wait,0);p->wait=0;} return was?0:0x103;}

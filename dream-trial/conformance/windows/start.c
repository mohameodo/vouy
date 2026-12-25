#include <windows.h>
#include <stdio.h>
int main(void){char h[4096];DWORD n=GetEnvironmentVariableA("FXHOME",h,4096);if(n){SetEnvironmentVariableA("HOME",h);SetEnvironmentVariableA("FXHOME",0);}
char*l=GetCommandLineA();if(*l=='"'){l=strchr(l+1,'"')+1;}else l=strchr(l,' ');while(*l==' ')l++;STARTUPINFOA s={sizeof s};s.dwFlags=STARTF_USESTDHANDLES;s.hStdInput=GetStdHandle(-10);s.hStdOutput=GetStdHandle(-11);s.hStdError=GetStdHandle(-12);PROCESS_INFORMATION p;
if(!CreateProcessA(0,l,0,0,1,0,0,0,&s,&p)){fprintf(stderr,"no start\n");return 98;}
CloseHandle(s.hStdInput);CloseHandle(s.hStdOutput);WaitForSingleObject(p.hProcess,INFINITE);DWORD e;GetExitCodeProcess(p.hProcess,&e);return e;}

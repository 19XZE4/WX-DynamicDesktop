#include <windows.h>
/* A stand-in for Explorer's 24H2 desktop: Progman > DefView (icons), WorkerW. At 25 s the
   desktop slides 40 px, as when a monitor is added; at 32 s it is destroyed and remade. */
HWND p; static LRESULT CALLBACK proc(HWND h,UINT m,WPARAM w,LPARAM l){return DefWindowProcW(h,m,w,l);}
static void make(void){HINSTANCE i=GetModuleHandleW(0);
 p=CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP|WS_EX_TOOLWINDOW,L"Progman",L"Program Manager",WS_POPUP|WS_VISIBLE|WS_CLIPCHILDREN,0,0,320,180,0,0,i,0);
 CreateWindowExW(0,L"WorkerW",L"",WS_CHILD|WS_VISIBLE,0,0,320,180,p,0,i,0);
 HWND d=CreateWindowExW(WS_EX_LAYERED,L"SHELLDLL_DefView",L"",WS_CHILD|WS_VISIBLE,0,0,320,180,p,0,i,0);
 SetLayeredWindowAttributes(d,0,255,LWA_ALPHA); SetWindowPos(d,HWND_TOP,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE);}
int WINAPI WinMain(HINSTANCE i,HINSTANCE a,LPSTR c,int s){
 const WCHAR*n[]={L"Progman",L"WorkerW",L"SHELLDLL_DefView"};
 for(int k=0;k<3;k++){WNDCLASSW w={0};w.lpfnWndProc=proc;w.hInstance=i;w.lpszClassName=n[k];RegisterClassW(&w);}
 make();DWORD t=GetTickCount();int stage=0;MSG m;SetTimer(0,1,200,0);
 while(GetMessageW(&m,0,0,0)>0){DispatchMessageW(&m);DWORD e=GetTickCount()-t;
  if(stage==0&&e>25000){stage=1;SetWindowPos(p,0,40,0,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);}
  if(stage==1&&e>32000){stage=2;DestroyWindow(p);make();}
  if(e>66000)break;}
 return 0;}

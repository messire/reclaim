using System; using System.Runtime.InteropServices; using System.Text; using System.Drawing; using System.Drawing.Imaging; using System.Collections.Generic;
public static class W {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X,Y; }
  public static IntPtr Find(uint pid) {
    IntPtr best = IntPtr.Zero; int area = 0;
    EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); if(p==pid && IsWindowVisible(h)){ RECT r; GetWindowRect(h,out r); int a=(r.R-r.L)*(r.B-r.T); if(a>area){area=a;best=h;} } return true; }, IntPtr.Zero);
    return best;
  }
  public static IntPtr FindByTitle(string t) {
    IntPtr best = IntPtr.Zero; int area=0;
    EnumWindows((h,l)=>{ if(!IsWindowVisible(h)) return true; var sb=new StringBuilder(256); GetWindowText(h,sb,256); if(sb.ToString()==t){ RECT r; GetWindowRect(h,out r); int a=(r.R-r.L)*(r.B-r.T); if(a>area){area=a;best=h;} } return true; }, IntPtr.Zero);
    return best;
  }
  // Puts the client area exactly at screen (0,0) with the given size.
  public static string Fit(IntPtr h, int cw, int ch) {
    RECT wr, cr; GetWindowRect(h,out wr); GetClientRect(h,out cr);
    POINT o = new POINT(); ClientToScreen(h, ref o);
    int fl = o.X-wr.L, ft = o.Y-wr.T;
    int fw = (wr.R-wr.L)-(cr.R-cr.L), fh=(wr.B-wr.T)-(cr.B-cr.T);
    SetWindowPos(h, IntPtr.Zero, -fl, -ft, cw+fw, ch+fh, 0x0040);
    System.Threading.Thread.Sleep(400);
    GetClientRect(h,out cr); POINT o2=new POINT(); ClientToScreen(h, ref o2);
    return String.Format("client {0}x{1} at {2},{3}; screen {4}x{5}", cr.R-cr.L, cr.B-cr.T, o2.X, o2.Y, GetSystemMetrics(0), GetSystemMetrics(1));
  }
  public static void Click(int x,int y,bool right,bool dbl){ SetCursorPos(x,y); System.Threading.Thread.Sleep(80);
    uint d = right?0x0008u:0x0002u, u = right?0x0010u:0x0004u;
    mouse_event(d,0,0,0,IntPtr.Zero); mouse_event(u,0,0,0,IntPtr.Zero);
    if(dbl){ System.Threading.Thread.Sleep(60); mouse_event(d,0,0,0,IntPtr.Zero); mouse_event(u,0,0,0,IntPtr.Zero);} }
  public static void Move(int x,int y){ SetCursorPos(x,y); }
  public static void Shot(string path,int w,int h){ using(var b=new Bitmap(w,h)){ using(var g=Graphics.FromImage(b)){ g.CopyFromScreen(0,0,0,0,new Size(w,h)); } b.Save(path, ImageFormat.Png);} }
}

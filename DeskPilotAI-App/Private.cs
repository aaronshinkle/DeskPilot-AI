// Greys out password managers in the pictures this window takes: Teach and replays.
// The engine does the same for the pictures the AI gets (src/desktop/win32/shield.rs). Keep the two lists alike.
// It knows programs, not web pages: a password manager inside a browser stays visible.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Runtime.InteropServices;
namespace DeskPilot {
internal static class Private {
 [StructLayout(LayoutKind.Sequential)] struct Box{public int L,T,R,B;}
 delegate bool Each(IntPtr h,IntPtr data);
 [DllImport("user32")] static extern bool EnumWindows(Each f,IntPtr data);
 [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32")] static extern bool IsIconic(IntPtr h);
 [DllImport("user32")] static extern bool GetWindowRect(IntPtr h,out Box b);
 [DllImport("user32")] static extern int GetWindowLong(IntPtr h,int i);
 [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr h,int what,out int value,int size);
 static readonly string[] Names={"1password","authenticator","bitwarden","credentialuibroker","dashlane","enpass","keepass","keeperpassword","lastpass","nordpass","passwordmanager","passwordsafe","protonpass","pwsafe","roboform"};
 internal static bool Is(string program){
    var s=program.ToLowerInvariant().Replace(" ","").Replace("-","").Replace("_","");return Names.Any(s.Contains);
 }
 // One look through all processes is quicker than asking for each window.
 static HashSet<uint> Running(){
    var found=new HashSet<uint>();
    foreach(var p in Process.GetProcesses())using(p)try{if(Is(p.ProcessName))found.Add((uint)p.Id);}catch(InvalidOperationException){}
    return found;
 }
 // Call this right after taking the picture, on the same thread. x and y are the screen position of its corner.
 internal static void Cover(Graphics g,int x,int y){
    var ids=Running();if(ids.Count>0)Cover(g,x,y,ids.Contains);
 }
 internal static void Cover(Graphics g,int x,int y,Func<uint,bool> hide){
    var front=new List<Rectangle>();
    Each each=(h,data)=>{
        Box b;int cloaked;uint pid;
        if(!IsWindowVisible(h)||IsIconic(h)||!GetWindowRect(h,out b)||b.R<=b.L||b.B<=b.T||DwmGetWindowAttribute(h,14,out cloaked,4)==0&&cloaked!=0)return true;
        GetWindowThreadProcessId(h,out pid);
        if(hide(pid))using(var part=new Region(new Rectangle(b.L-x,b.T-y,b.R-b.L,b.B-b.T))){
            foreach(var f in front)part.Exclude(f);
            g.FillRegion(Brushes.DimGray,part);
        }
        // See-through windows hide nothing. The others have an invisible edge of up to 10 pixels.
        else if((GetWindowLong(h,-20)&0x80020)==0&&b.R-b.L>20&&b.B-b.T>10)front.Add(new Rectangle(b.L-x+10,b.T-y,b.R-b.L-20,b.B-b.T-10));
        return true;
    };
    EnumWindows(each,IntPtr.Zero);GC.KeepAlive(each);
 }
}
}

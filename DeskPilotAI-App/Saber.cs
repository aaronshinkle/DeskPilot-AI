using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Controls;
namespace DeskPilot {
// A humming swoosh with every longer mouse movement of the AI. Made here from a few waves, not taken from a film.
// It has its own way to the speakers, because Windows' simple player would cut it off at the click that follows.
internal static class Saber {
 const int Rate=44100,Length=Rate/2;
 [StructLayout(LayoutKind.Sequential,Pack=1)] struct Format{public short Tag,Channels;public int Rate,Bytes;public short Block,Bits,Extra;}
 [StructLayout(LayoutKind.Sequential)] struct Header{public IntPtr Data;public int Size,Used;public IntPtr User;public int Flags,Loops;public IntPtr Next,Own;}
 [DllImport("winmm")] static extern int waveOutOpen(out IntPtr h,int device,ref Format format,IntPtr callback,IntPtr user,int flags);
 [DllImport("winmm")] static extern int waveOutPrepareHeader(IntPtr h,IntPtr header,int size);
 [DllImport("winmm")] static extern int waveOutUnprepareHeader(IntPtr h,IntPtr header,int size);
 [DllImport("winmm")] static extern int waveOutWrite(IntPtr h,IntPtr header,int size);
 [DllImport("winmm")] static extern int waveOutReset(IntPtr h);
 [DllImport("winmm")] static extern int waveOutClose(IntPtr h);
 static readonly object gate=new object();
 static readonly IntPtr[] sounds=new IntPtr[3];
 static IntPtr open,playing;static int turn;
 // Three soft swings that differ a little, so that a quiz does not sound like a stuck record.
 internal static short[] Swing(int which){
    double pitch=new[]{1,0.94,1.06}[which],a=0,b=0,low=0,lower=0,rumble=0;var o=new short[Length];var noise=new Random(3+which);
    for(int i=0;i<Length;i++){
        // Comes up slowly, is nearest at 42 percent, and fades out. No hard edge anywhere.
        double t=(double)i/Length,x=t<0.42?t/0.42:(1-t)/0.58,near=x*x*(3-2*x);
        double f=196*pitch*(1+0.14*near);a+=f/Rate;b+=f*1.006/Rate;
        double tone=0;for(int k=1;k<=4;k++)tone+=Math.Pow(k,-1.25)*(k<3?1:0.35+0.65*near)*(Math.Sin(2*Math.PI*k*a)+Math.Sin(2*Math.PI*k*b));
        double cut=0.02+0.10*near;low+=cut*(noise.NextDouble()*2-1-low);lower+=cut*(low-lower);rumble+=0.012*(lower-rumble);
        o[i]=(short)(7200*near*(0.22*tone+0.25*(lower-rumble)/Math.Sqrt(cut)));
    }
    return o;
 }
 static IntPtr Sound(int which){
    if(sounds[which]!=IntPtr.Zero)return sounds[which];
    var wave=Swing(which);var data=Marshal.AllocHGlobal(wave.Length*2);Marshal.Copy(wave,0,data,wave.Length);
    var header=Marshal.AllocHGlobal(Marshal.SizeOf(typeof(Header)));Marshal.StructureToPtr(new Header{Data=data,Size=wave.Length*2},header,false);
    return sounds[which]=header;
 }
 // Returns Windows' error number, or 0. Never waits for a swing that is just being started.
 internal static int Play(){
    if(!Monitor.TryEnter(gate))return 0;
    try{
        Close();int size=Marshal.SizeOf(typeof(Header));
        var format=new Format{Tag=1,Channels=1,Rate=Rate,Bytes=Rate*2,Block=2,Bits=16};
        int bad=waveOutOpen(out open,-1,ref format,IntPtr.Zero,IntPtr.Zero,0);if(bad!=0){open=IntPtr.Zero;return bad;}
        var next=Sound(turn++%3);bad=waveOutPrepareHeader(open,next,size);if(bad==0){playing=next;bad=waveOutWrite(open,next,size);}
        return bad;
    }finally{Monitor.Exit(gate);}
 }
 static void Close(){
    if(open==IntPtr.Zero)return;
    waveOutReset(open);if(playing!=IntPtr.Zero)waveOutUnprepareHeader(open,playing,Marshal.SizeOf(typeof(Header)));
    waveOutClose(open);open=playing=IntPtr.Zero;
 }
 // Gives the speakers back after a task.
 internal static void Rest(){lock(gate)Close();}
}
internal sealed partial class Program {
 bool rechecking;int offline;internal int Swings;bool noSaber;
 bool SaberOn{get{return Check("ChkSaber");}}
 void SetupSaber(){
    var box=(CheckBox)main.FindName("ChkSaber");box.IsChecked=saved.Get("saberSound",true);
    box.Click+=(s,e)=>{SaveState();Swoosh();};
 }
 void Swoosh(){
    // Longer and louder than the click, so an open microphone could take it for somebody speaking.
    if(!SaberOn||Mic&&!muted)return;
    Swings++;
#if !FIXTURE
    ThreadPool.QueueUserWorkItem(delegate{
        int bad=Saber.Play();
        if(bad!=0&&!noSaber){noSaber=true;Post(delegate{Line("SOUND","Windows could not play the saber sound (error "+bad+").","WARN");});}
    });
#endif
 }
}
}

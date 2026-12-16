using System;
using System.Runtime.InteropServices;

// Guest-only display test. Query the actual OS work area and the outer frame in physical pixels.
public sealed class LabDisplay {
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct Mode {
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string Device;
        public ushort Spec,Driver,Size,DriverExtra;
        public uint Fields;
        public int Left,Top,Orientation,FixedOutput;
        public short Color,Duplex,YResolution,TTOption,Collate;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string FormName;
        public ushort LogPixels;
        public int Bpp,Width,Height,Flags,Frequency;
        public int IcmMethod,IcmIntent,MediaType,DitherType,Reserved1,Reserved2,PanningWidth,PanningHeight;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left,Top,Right,Bottom; }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool EnumDisplaySettings(string device, int i,ref Mode mode);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int ChangeDisplaySettings(ref Mode mode,uint flags);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action,uint param,out Rect rect,uint flags);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window,uint attribute,out Rect rect,int size);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    public int Width,Height,Left,Top,Right,Bottom,WorkLeft,WorkTop,WorkRight,WorkBottom;
    public bool Fits;
    public void Capture(string target) {
        if(!Fits || Left<0 || Top<0 || Right>Width || Bottom>Height || Right<=Left || Bottom<=Top)
            throw new InvalidOperationException("Window bounds are invalid.");
        IntPtr before=SetThreadDpiAwarenessContext(new IntPtr(-4));
        try {
            using (var bmp=new System.Drawing.Bitmap(Right-Left,Bottom-Top)) {
                using (var g=System.Drawing.Graphics.FromImage(bmp)) {
                    g.CopyFromScreen(Left,Top,0,0,bmp.Size);
                }
                bmp.Save(target,target.EndsWith(".png",StringComparison.OrdinalIgnoreCase) ?
                    System.Drawing.Imaging.ImageFormat.Png : System.Drawing.Imaging.ImageFormat.Jpeg);
            }
        } finally { SetThreadDpiAwarenessContext(before); }
    }
    static Mode Read() {
        Mode m=new Mode(); m.Size=(ushort)Marshal.SizeOf(typeof(Mode));
        if(!EnumDisplaySettings(null,-1,ref m)) throw new InvalidOperationException("Display not available.");
        return m;
    }
    public static string Change(int width,int height) {
        if(!Environment.MachineName.StartsWith("AIC-QA-",StringComparison.OrdinalIgnoreCase) ||
           width<1024||width>3840||height<768||height>2160) throw new InvalidOperationException("Not a guest display.");
        Mode m=Read();
        if(m.Width==width&&m.Height==height)return "current";
        m.Width=width;m.Height=height;m.Fields=0x00180000;
        int test=ChangeDisplaySettings(ref m,2);
        if(test!=0)return "unsupported "+test;
        return "changed "+ChangeDisplaySettings(ref m,1);
    }
    public static LabDisplay Measure(IntPtr window) {
        IntPtr before=SetThreadDpiAwarenessContext(new IntPtr(-4));
        try {
            Mode m=Read();
            Rect work,frame;
            if(!SystemParametersInfo(48,0,out work,0)||DwmGetWindowAttribute(window,9,out frame,Marshal.SizeOf(typeof(Rect)))!=0)
                throw new InvalidOperationException("Desktop metrics not available");
            return new LabDisplay {
                Width=m.Width,Height=m.Height,Left=frame.Left,Top=frame.Top,Right=frame.Right,Bottom=frame.Bottom,
                WorkLeft=work.Left, WorkTop=work.Top, WorkRight=work.Right, WorkBottom=work.Bottom,
                Fits=frame.Left>=work.Left&&frame.Right<=work.Right&&frame.Top>=work.Top&&frame.Bottom<=work.Bottom
            };
        } finally {SetThreadDpiAwarenessContext(before);}
    }
}

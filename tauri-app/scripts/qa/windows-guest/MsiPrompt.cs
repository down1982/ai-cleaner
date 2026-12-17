using System;
using System.Text;
using System.Runtime.InteropServices;
internal static class MsiSafe {
    private delegate bool Callback(IntPtr window, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Callback callback, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr state);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW",ExactSpelling=true)]
    private static extern IntPtr ReadControl(IntPtr window, uint msg, IntPtr count, StringBuilder output, uint flags, uint timeout, out IntPtr copied);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder output, int capacity);

    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint msg, IntPtr a, IntPtr b);
    private static string TextOf(IntPtr w) {
        StringBuilder b=new StringBuilder(1024);
        IntPtr copied;
        ReadControl(w,0xD,new IntPtr(b.Capacity),b,2,400,out copied);
        return b.ToString();
    }
    [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr h);
    private static string ClassOf(IntPtr w) {
        StringBuilder b=new StringBuilder(128);
        GetClassName(w,b,b.Capacity);
        return b.ToString();
    }
    private static bool SameProcess(IntPtr w,int pid) {
        int owner;
        GetWindowThreadProcessId(w,out owner);
        return owner==pid && IsWindowVisible(w);
    }
    private static bool Desired(string text,int button) {
        string label=text.Replace("&","").Trim().ToLowerInvariant();
        if(button==6)return label=="是(y)" || label=="是" || label=="yes";
        if(button==7)return label=="否(n)" || label=="否" || label=="no";
        return button==1 && (label=="确定" || label=="确定(o)" || label=="ok");
    }
    internal static string Inspect(int pid) {
        StringBuilder info=new StringBuilder();
        EnumWindows(delegate(IntPtr w,IntPtr arg) {
            if(!SameProcess(w,pid))return true;
            info.Append(ClassOf(w)+" "+TextOf(w));
            EnumChildWindows(w,delegate(IntPtr child,IntPtr state) {
                if(SameProcess(child,pid))info.Append(" | "+ClassOf(child)+":"+GetDlgCtrlID(child)+" "+TextOf(child));
                return info.Length<700;
            },IntPtr.Zero);
            return info.Length<700;
        },IntPtr.Zero);
        return info.ToString();
    }
    internal static string Respond(int pid, int button, string token) {
        string pressed="";
        EnumWindows(delegate(IntPtr w,IntPtr arg) {
            if (!SameProcess(w,pid)) return true;
            string title=TextOf(w);
            if(title!="Windows Installer" && !title.Contains("AIC QA MSI "+token.Substring("AICLab-".Length)))return true;
            string label=title;
            IntPtr target=IntPtr.Zero;
            int targets=0;
            bool yes=false,no=false;
            EnumChildWindows(w,delegate(IntPtr sub,IntPtr state) {
                if(!SameProcess(sub,pid))return true;
                string text=TextOf(sub);
                label+=" "+text;
                if(!ClassOf(sub).Equals("Button",StringComparison.OrdinalIgnoreCase)||!IsWindowEnabled(sub))return true;
                yes |= Desired(text,6);
                no |= Desired(text,7);
                if(Desired(text,button)){target=sub;targets++;}
                return true;
            },IntPtr.Zero);
            if(button==6 || button==7) {
                if(!yes || !no || (label.IndexOf("uninstall",StringComparison.OrdinalIgnoreCase)<0 &&
                      !label.Contains("卸载") && !label.Contains("删除") && !label.Contains("移除")))return true;
            } else if(button!=1 || !label.Contains(token))return true;
            if(targets!=1 || !SameProcess(target,pid) || !IsWindowEnabled(target))return true;
            if(PostMessage(target,0xF5,IntPtr.Zero,IntPtr.Zero))pressed=label.Trim();
            return pressed.Length==0;
        },IntPtr.Zero);
        return pressed;
    }
}
public static class GuestPrompt {
    public static string Inspect(int pid) {return MsiSafe.Inspect(pid);}
    public static string Respond(int pid,int button,string token) {
        if(!System.Text.RegularExpressions.Regex.IsMatch(token,@"^AICLab-[0-9a-f]{12}$"))return "";
        return MsiSafe.Respond(pid,button,token);
    }
}

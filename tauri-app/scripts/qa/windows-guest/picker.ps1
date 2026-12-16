# The guest controller checks the VM, disc, EXE, process ID and exact test
# folder before loading this file. Never send global keystrokes.
function Submit-LabFolder([int]$OwnerId,[string]$Action,[string]$Directory) {
    $null=Assert-LabMachine
    if ($job.mode -ne 'extended' -or $OwnerId -le 0 -or $OwnerId -ne $AppProcess -or $Directory -cne $choice) {
        throw 'Unexpected folder picker request.'
    }
    $expected=if ($Action -eq 'pick-history') {'选择包含 AI Cleaner 备份 ZIP 的目录'}else{'选择位置，恢复时将在这里新建文件夹'}
    $cancel=$Action -eq 'pick-cancel'
    # Use the actual controls of the verified Windows folder dialog. Some
    # versions of the shell omit these controls from the automation tree.
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class LabPickerWindow {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern int GetClassName(IntPtr hwnd,System.Text.StringBuilder name,int count);
    delegate bool Visit(IntPtr hwnd,IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent,Visit visit,IntPtr context);
    static string ClassOf(IntPtr hw) {
        var buf=new System.Text.StringBuilder(128);
        GetClassName(hw,buf,buf.Capacity);
        return buf.ToString();
    }
    public static string Describe(IntPtr hw) {
        return ClassOf(hw)+"#"+GetDlgCtrlID(hw)+"/"+ClassOf(GetParent(hw))+"#"+GetDlgCtrlID(GetParent(hw));
    }
    public static IntPtr[] Children(IntPtr dialog,int pid) {
        var list=new System.Collections.Generic.List<IntPtr>();
        EnumChildWindows(dialog,delegate(IntPtr hw,IntPtr ctx) {
            uint owner;
            GetWindowThreadProcessId(hw,out owner);
            if(owner==pid && IsWindowVisible(hw) && IsWindowEnabled(hw)) list.Add(hw);
            return true;
        },IntPtr.Zero);
        return list.ToArray();
    }
    [DllImport("user32.dll")] static extern bool IsChild(IntPtr parent,IntPtr child);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW")]
    static extern IntPtr SetText(IntPtr hw,uint msg,IntPtr wp,string value,uint flags,uint ms,out IntPtr result);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW")]
    static extern IntPtr GetText(IntPtr hw,uint msg,IntPtr wp,System.Text.StringBuilder text,uint flags,uint ms,out IntPtr result);
    [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW")]
    static extern IntPtr Click(IntPtr hw,uint msg,IntPtr wp,IntPtr lp,uint flags,uint ms,out IntPtr result);
    static void CheckChild(int pid,IntPtr dialog,IntPtr child,string cls) {
        uint owner;
        GetWindowThreadProcessId(child,out owner);
        if (owner!=pid || !IsChild(dialog,child) || !IsWindowEnabled(child) ||
            !IsWindowVisible(child) || ClassOf(child)!=cls) throw new InvalidOperationException("Invalid picker child.");
    }
    public static void Submit(int pid,string title,IntPtr dialog,IntPtr button,IntPtr edit,string dir,bool cancel) {
        if(Find(pid,title)!=dialog || dialog==IntPtr.Zero) throw new InvalidOperationException("Picker changed.");
        IntPtr result;
        if(!cancel) {
            CheckChild(pid,dialog,edit,"Edit");
            int id=GetDlgCtrlID(edit);
            if((id!=1152 && id!=1148 && id!=1001) || !System.IO.Directory.Exists(dir)) throw new InvalidOperationException("Invalid picker edit.");
            if(SetText(edit,0x000C,IntPtr.Zero,dir,2,5000,out result)==IntPtr.Zero || result==IntPtr.Zero)
                throw new InvalidOperationException("Folder text was rejected.");
            System.Threading.Thread.Sleep(250);
            CheckChild(pid,dialog,edit,"Edit");
            var text=new System.Text.StringBuilder(1024);
            if(GetText(edit,0x000D,new IntPtr(text.Capacity),text,2,5000,out result)==IntPtr.Zero || text.ToString()!=dir)
                throw new InvalidOperationException("Picked path was changed.");
        }
        CheckChild(pid,dialog,button,"Button");
        if(Find(pid,title)!=dialog || GetParent(button)!=dialog || GetDlgCtrlID(button)!=(cancel?2:1))
            throw new InvalidOperationException("Unexpected folder button.");
        if(Click(button,0x00F5,IntPtr.Zero,IntPtr.Zero,2,10000,out result)==IntPtr.Zero)
            throw new InvalidOperationException("Could not submit the directory dialog.");
    }
    public static IntPtr Find(int pid,string title) {
        IntPtr p=IntPtr.Zero;
        while ((p=FindWindowEx(IntPtr.Zero,p,"#32770",title))!=IntPtr.Zero) {
            uint owner;
            GetWindowThreadProcessId(p,out owner);
            if (owner==pid && IsWindowVisible(p)) return p;
        }
        return IntPtr.Zero;
    }
}
"@
    $end=[DateTime]::UtcNow.AddSeconds(30)
    $diagnostic=''
    while([DateTime]::UtcNow -lt $end) {
        $hwnd=[LabPickerWindow]::Find($OwnerId,$expected)
        if ($hwnd -ne [IntPtr]::Zero) {
            $buttonId=if($cancel){2}else{1}
            $found=@()
            $edits=@()
            $buttons=@()
            foreach($child in [LabPickerWindow]::Children($hwnd,$OwnerId)){
                $id=[LabPickerWindow]::Describe($child)
                if($id -match '^(Edit|Button|ComboBox)'){ $found+=$id }
                if($id -match ('^Button#'+$buttonId+'/')){$buttons+=$child}
                # Windows 11 can expose edt1 (1152) directly below the folder dialog.
                if($id -match '^Edit#(1001|1148)/ComboBox#' -or $id -match '^Edit#(1148|1152)/#32770#'){$edits+=$child}
            }
            $diagnostic=$found -join ','
            if($buttons.Count -ne 1 -or (!$cancel -and $edits.Count -ne 1)){Start-Sleep -Milliseconds 200;continue}
            $inputHandle=if($cancel){ [IntPtr]::Zero }else{ $edits[0] }
            [LabPickerWindow]::Submit($OwnerId,$expected,$hwnd,$buttons[0],$inputHandle,$Directory,$cancel)
            return @{cancelled=$cancel;action=$Action;owner=$OwnerId}
        }
        Start-Sleep -Milliseconds 180
    }
    throw "No eligible native picker. $diagnostic"
}

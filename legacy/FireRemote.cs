// Fire Remote: gives each button on the Fire TV remote an action you choose.
// Listens only to the remote (its vendor report 0xEF, sent by the FireRemoteFix driver).
using System; using System.Collections.Generic; using System.Diagnostics; using System.Drawing; using System.IO; using System.Linq;
using System.Reflection; using System.Runtime.InteropServices; using System.Text; using System.Threading; using System.Web.Script.Serialization; using System.Windows.Forms;
[assembly: AssemblyTitle("Fire Remote")] [assembly: AssemblyVersion("1.1.0.0")]

class RemoteButton { public string Id, Name, Default; public int Code; public RemoteButton(int c, string id, string n, string d){ Code=c; Id=id; Name=n; Default=d; } }

static class Remote {
  public static readonly RemoteButton[] All = {
    new RemoteButton(0x0166,"power","Power","Nothing"), new RemoteButton(0x020221,"alexa","Alexa (mic)","Nothing"),
    new RemoteButton(0x0152,"up","Up","Up arrow"), new RemoteButton(0x0151,"down","Down","Down arrow"),
    new RemoteButton(0x0150,"left","Left","Left arrow"), new RemoteButton(0x014F,"right","Right","Right arrow"), new RemoteButton(0x0158,"center","Center","Enter"),
    new RemoteButton(0x01F1,"back","Back","Browser back"), new RemoteButton(0x020223,"home","Home","open https://www.youtube.com"), new RemoteButton(0x020040,"menu","Menu","Fullscreen (F)"),
    new RemoteButton(0x0200B4,"rewind","Rewind","Left arrow"), new RemoteButton(0x0200CD,"play","Play / pause","Play / pause"), new RemoteButton(0x0200B3,"forward","Fast forward","Right arrow"),
    new RemoteButton(0x0200E9,"volup","Volume up","Volume up"), new RemoteButton(0x0200EA,"voldown","Volume down","Volume down"), new RemoteButton(0x0200E2,"mute","Mute","Mute"),
    new RemoteButton(0xA1,"app1","App: top left","open https://www.primevideo.com"), new RemoteButton(0xA2,"app2","App: top right","open https://www.netflix.com"),
    new RemoteButton(0xA3,"app3","App: bottom left","open https://www.disneyplus.com"), new RemoteButton(0xA4,"app4","App: bottom right","open https://music.amazon.com") };
  // -1 = not a button report, 0 = release, otherwise the button code. Keys: 01kk, media: 02hhll, apps: A1..A4
  public static int Decode(byte[] r, int o, int n){
    if(n<4 || r[o]!=0xEF) return -1; int a=r[o+1], b=r[o+2], c=r[o+3];
    if(a==0) return 0; if(a==1) return 0x0100|b; if(a==2) return 0x020000|c<<8|b; return a; }
}

class Act { public string Open; public ushort[] Keys; public bool Repeat, Voice; public uint Mouse; }
static class Actions {
  public static readonly string[,] Presets = { {"Nothing",""}, {"Volume up","volume_up"}, {"Volume down","volume_down"}, {"Mute","volume_mute"}, {"Play / pause","play_pause"}, {"Next track","next_track"}, {"Previous track","prev_track"},
    {"Fullscreen (F)","f"}, {"Fullscreen (F11)","f11"}, {"Escape","esc"}, {"Space","space"}, {"Enter","enter"}, {"Up arrow","up"}, {"Down arrow","down"}, {"Left arrow","left"}, {"Right arrow","right"},
    {"Browser back","alt+left"}, {"Next tab","ctrl+tab"}, {"Previous tab","ctrl+shift+tab"}, {"Close tab","ctrl+w"}, {"Switch window","alt+tab"}, {"Show desktop","win+d"}, {"Captions (C)","c"},
    {"Windows key","win"}, {"Left click","left_click"}, {"Right click","right_click"}, {"Middle click","middle_click"}, {"Voice typing","win+h"}, {"Voice control","voice_control"} };
  static readonly Dictionary<string,string> Alias = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase){ {"next","next_track"}, {"previous","prev_track"}, {"prev","prev_track"}, {"windows","win"}, {"start menu","win"}, {"escape key","esc"}, {"vol up","volume_up"}, {"vol down","volume_down"}, {"fullscreen","f"} };
  static readonly Dictionary<string,ushort> K = Build();
  static Dictionary<string,ushort> Build(){ var d=new Dictionary<string,ushort>();
    for(char c='a';c<='z';c++) d[c.ToString()]=(ushort)char.ToUpper(c); for(char c='0';c<='9';c++) d[c.ToString()]=c; for(int i=1;i<=24;i++) d["f"+i]=(ushort)(0x6F+i);
    var s="ctrl 11 control 11 shift 10 alt 12 win 5B enter D space 20 esc 1B escape 1B tab 9 backspace 8 delete 2E insert 2D home 24 end 23 pageup 21 pagedown 22 up 26 down 28 left 25 right 27 volume_mute AD volume_down AE volume_up AF next_track B0 prev_track B1 stop B2 play_pause B3 browser_back A6 browser_forward A7 refresh A8 comma BC period BE minus BD equals BB slash BF printscreen 2C".Split(' ');
    for(int i=0;i<s.Length;i+=2) d[s[i]]=Convert.ToUInt16(s[i+1],16); return d; }
  static readonly HashSet<ushort> Rep = new HashSet<ushort>{0x25,0x26,0x27,0x28,0xAE,0xAF,0x21,0x22,8};
  // Returns null and sets err when the text isn't understood.
  public static Act Parse(string text, out string err){
    err=null; text=(text??"").Trim();
    for(int i=0;i<Presets.GetLength(0);i++) if(string.Equals(Presets[i,0],text,StringComparison.OrdinalIgnoreCase)){ text=Presets[i,1]; break; }
    string al; if(Alias.TryGetValue(text,out al)) text=al;
    if(text=="") return new Act();
    var lt=text.ToLowerInvariant(); if(lt=="left_click") return new Act{Mouse=2}; if(lt=="right_click") return new Act{Mouse=8}; if(lt=="middle_click") return new Act{Mouse=0x20}; if(lt=="voice_control") return new Act{Voice=true};
    if(text.StartsWith("open ",StringComparison.OrdinalIgnoreCase)){ var t=text.Substring(5).Trim().Trim('"'); if(t==""){ err="add a website or file after 'open'"; return null; } return new Act{Open=t}; }
    if(text.StartsWith("https://",StringComparison.OrdinalIgnoreCase)||text.StartsWith("http://",StringComparison.OrdinalIgnoreCase)) return new Act{Open=text};
    var ks=new List<ushort>(); foreach(var p in text.ToLowerInvariant().Split('+')){ ushort v; if(!K.TryGetValue(p.Trim(),out v)){ err="don't know the key '"+p.Trim()+"'"; return null; } ks.Add(v); }
    return new Act{Keys=ks.ToArray(),Repeat=ks.Count==1&&Rep.Contains(ks[0])}; }
}

static class Sender {
  [StructLayout(LayoutKind.Sequential)] struct KI { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct MI { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit,Size=40)] struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KI ki; [FieldOffset(8)] public MI mi; }
  [DllImport("user32.dll",SetLastError=true)] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint c, uint t);
  static INPUT One(ushort vk, bool up){ var i=new INPUT(); i.type=1; i.ki.vk=vk; i.ki.scan=(ushort)MapVirtualKey(vk,0);
    bool ext=(vk>=0x21&&vk<=0x2E)||vk==0x5B||(vk>=0xA6&&vk<=0xB7); i.ki.flags=(ext?1u:0)|(up?2u:0); return i; }
  public static bool Click(uint down){ var a=new INPUT[2]; a[0].mi.flags=down; a[1].mi.flags=down*2; return SendInput(2,a,40)==2; }
  public static bool Keys(ushort[] k){ var l=k.Select(v=>One(v,false)).Concat(k.Reverse().Select(v=>One(v,true))).ToArray(); return SendInput((uint)l.Length,l,40)==l.Length; }
}

class Config {
  public static string PathName = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),"FireRemote","config.json");
  public Dictionary<string,string> Map = Remote.All.ToDictionary(b=>b.Id,b=>b.Default);
  public static Config Load(out string warn){ var c=new Config(); warn=null; if(!File.Exists(PathName)) return c;
    try { var d=new JavaScriptSerializer().Deserialize<Dictionary<string,string>>(File.ReadAllText(PathName)); foreach(var kv in d) if(c.Map.ContainsKey(kv.Key)) c.Map[kv.Key]=kv.Value??""; }
    catch(Exception e){ var bak=PathName+".unreadable"; try { File.Copy(PathName,bak,true); } catch {} warn="Your settings file couldn't be read, so defaults are in use. The old file was kept as "+bak+" ("+e.Message+")"; }
    return c; }
  public void Save(){ Directory.CreateDirectory(Path.GetDirectoryName(PathName)); var sb=new StringBuilder("{\r\n"); var js=new JavaScriptSerializer();
    sb.Append(string.Join(",\r\n",Remote.All.Select(b=>"  "+js.Serialize(b.Id)+": "+js.Serialize(Map[b.Id])))); sb.Append("\r\n}\r\n");
    var t=PathName+".tmp"; File.WriteAllText(t,sb.ToString()); if(File.Exists(PathName)) File.Replace(t,PathName,null); else File.Move(t,PathName); }
}

// Press/release logic, separate from Windows so it can be tested.
class Engine {
  public Func<int,Act> Lookup; public Func<Act,string> Run; public Action<int,string> Seen=delegate{}; public bool Paused;
  int held; Act act; long next, stop;
  public void Report(int code, long now){ if(code<0) return; if(code==held) return; held=code; act=null; if(code==0) return;
    if(Paused){ Seen(code,"paused"); return; }
    var a=Lookup(code); string r=a==null?null:Run(a); Seen(code,r); if(a!=null&&a.Repeat&&r==null){ act=a; next=now+400; stop=now+15000; } }
  public void Tick(long now){ if(act==null) return; if(now>stop||Paused){ act=null; return; } if(now>=next){ Run(act); next=now+90; } }
  public void Reset(){ held=0; act=null; }
}

class MainForm : Form {
  [StructLayout(LayoutKind.Sequential)] struct RID { public ushort page, usage; public uint flags; public IntPtr hwnd; }
  [DllImport("user32.dll",SetLastError=true)] static extern bool RegisterRawInputDevices(RID[] r, uint n, uint size);
  [DllImport("user32.dll")] static extern uint GetRawInputData(IntPtr h, uint cmd, byte[] d, ref uint size, uint hdr);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern uint GetRawInputDeviceInfo(IntPtr h, uint cmd, StringBuilder d, ref uint size);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern uint RegisterWindowMessage(string s);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static readonly uint ShowMsg = RegisterWindowMessage("FireRemote.Show");
  const string RunKey=@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run";
  readonly Dictionary<IntPtr,bool> ours=new Dictionary<IntPtr,bool>(); readonly Dictionary<string,ComboBox> boxes=new Dictionary<string,ComboBox>(); readonly Dictionary<string,Label> names=new Dictionary<string,Label>();
  readonly Dictionary<int,Act> live=new Dictionary<int,Act>(); readonly Config cfg; readonly Engine eng=new Engine(); readonly NotifyIcon tray=new NotifyIcon(); readonly System.Windows.Forms.Timer tick=new System.Windows.Forms.Timer();
  readonly Label status=new Label(); readonly CheckBox auto=new CheckBox(), test=new CheckBox(); readonly HashSet<string> tried=new HashSet<string>(); static readonly Act TestAct=new Act{Keys=new ushort[]{0xAF},Repeat=true}; readonly ToolStripMenuItem pause=new ToolStripMenuItem("Pause remote"); bool quit, startHidden, loading=true; Label lit;
  static readonly Color Ink=Color.FromArgb(32,36,44), Soft=Color.FromArgb(104,112,125), Page=Color.FromArgb(247,248,250), Good=Color.FromArgb(24,122,72), Bad=Color.FromArgb(180,40,40);

  void SetTest(){ tried.Clear(); foreach(var b in Remote.All){ boxes[b.Id].Enabled=!test.Checked; names[b.Id].BackColor=Page; names[b.Id].ForeColor=Ink; } lit=null;
    Say(test.Checked?"Test mode: press every button once. Your own layout is kept.":"Test mode off. Your own layout is back.",Good); }
  public MainForm(bool hidden, bool testing){
    startHidden=hidden; string warn; cfg=Config.Load(out warn);
    Text="Fire Remote"; Icon=MakeIcon(); BackColor=Page; ForeColor=Ink; Font=new Font("Segoe UI",9.5f); AutoScaleMode=AutoScaleMode.Dpi; AutoScaleDimensions=new SizeF(96,96);
    FormBorderStyle=FormBorderStyle.FixedSingle; MaximizeBox=false; StartPosition=FormStartPosition.CenterScreen; ClientSize=new Size(820,560);
    Controls.Add(new Label{Text="What should each button do?",Font=new Font("Segoe UI Semibold",15f),Location=new Point(20,14),AutoSize=true});
    Controls.Add(new Label{Text="Pick from the list, or type your own: a shortcut like ctrl+shift+t, or open followed by a website, file or app.\r\nPress a button on the remote to find it here. Changes save when you press Enter or move on.",ForeColor=Soft,Location=new Point(22,48),AutoSize=true});
    int half=(Remote.All.Length+1)/2;
    for(int i=0;i<Remote.All.Length;i++){ var b=Remote.All[i]; int x=i<half?20:420, y=98+(i%half)*37;
      var l=new Label{Text=b.Name,Location=new Point(x,y),Size=new Size(140,28),TextAlign=ContentAlignment.MiddleLeft,Padding=new Padding(4,0,0,0)};
      var c=new ComboBox{Location=new Point(x+144,y+1),Width=228,DropDownStyle=ComboBoxStyle.DropDown,MaxDropDownItems=14,AccessibleName=b.Name};
      for(int p=0;p<Actions.Presets.GetLength(0);p++) c.Items.Add(Actions.Presets[p,0]); c.Text=cfg.Map[b.Id]; var bb=b;
      c.SelectionChangeCommitted+=delegate{ BeginInvoke((Action)(()=>Apply(bb,c,true))); }; c.Leave+=delegate{ Apply(bb,c,true); };
      c.KeyDown+=(s,e)=>{ if(e.KeyCode==Keys.Enter&&!c.DroppedDown){ Apply(bb,c,true); e.SuppressKeyPress=true; } }; c.MouseWheel+=(s,e)=>{ if(!c.DroppedDown) ((HandledMouseEventArgs)e).Handled=true; };
      Controls.Add(l); Controls.Add(c); boxes[b.Id]=c; names[b.Id]=l; Apply(b,c,false); }
    status.Location=new Point(20,486); status.Size=new Size(780,24); status.Font=new Font("Segoe UI Semibold",9.5f); Controls.Add(status);
    auto.Text="Start with Windows"; auto.Location=new Point(24,518); auto.AutoSize=true; auto.Checked=Microsoft.Win32.Registry.GetValue(RunKey,"FireRemote",null)!=null; auto.CheckedChanged+=delegate{ SetAuto(); }; Controls.Add(auto);
    test.Text="Test mode: every button is Volume up"; test.Location=new Point(200,518); test.AutoSize=true; test.CheckedChanged+=delegate{ SetTest(); }; Controls.Add(test);
    var hide=new Button{Text="Hide to tray",Location=new Point(690,514),Size=new Size(110,30),FlatStyle=FlatStyle.System}; hide.Click+=delegate{ Hide(); }; Controls.Add(hide);
    var menu=new ContextMenuStrip(); menu.Items.Add("Set up buttons...",null,delegate{ Reveal(); }); pause.CheckOnClick=true; pause.CheckedChanged+=delegate{ eng.Paused=pause.Checked; tray.Text=pause.Checked?"Fire Remote (paused)":"Fire Remote"; }; menu.Items.Add(pause); menu.Items.Add("Exit",null,delegate{ quit=true; Close(); });
    tray.Icon=Icon; tray.Text="Fire Remote"; tray.ContextMenuStrip=menu; tray.DoubleClick+=delegate{ Reveal(); }; tray.Visible=true;
    eng.Lookup=c=>{ if(test.Checked) return TestAct; Act a; return live.TryGetValue(c,out a)?a:null; }; eng.Run=RunAct; eng.Seen=Seen; tick.Interval=15; tick.Tick+=delegate{ eng.Tick(Environment.TickCount&0x7fffffff); }; tick.Start();
    Say("Ready. Press a button on the remote.",Soft); if(warn!=null) Say(warn,Bad); loading=false; ActiveControl=hide; if(testing) test.Checked=true; }

  void Apply(RemoteButton b, ComboBox c, bool save){ string err; var a=Actions.Parse(c.Text,out err); c.ForeColor=a==null?Bad:Ink;
    if(a==null){ if(!loading) Say(b.Name+": "+err+". Not saved, so it still does: "+(cfg.Map[b.Id]==""?"Nothing":cfg.Map[b.Id])+".",Bad); if(!live.ContainsKey(b.Code)) live[b.Code]=new Act(); return; }
    live[b.Code]=a; if(!save||loading||cfg.Map[b.Id]==c.Text.Trim()) return; cfg.Map[b.Id]=c.Text.Trim(); try { cfg.Save(); Say(b.Name+" saved.",Good); } catch(Exception e){ Say("Could not save: "+e.Message,Bad); } }
  string RunAct(Act a){ try { if(a.Voice){ // Windows Voice access: start it, or wake it / put it to sleep (Alt+Shift+B) when it is already open
      var ps=Process.GetProcessesByName("voiceaccess"); foreach(var p in ps) p.Dispose();
      if(ps.Length==0) Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"voiceaccess.exe")){UseShellExecute=true}); else if(!Sender.Keys(new ushort[]{0x12,0x10,0x42})) return "Windows blocked the key press"; }
      else if(a.Open!=null) Process.Start(new ProcessStartInfo(a.Open){UseShellExecute=true}); else if(a.Mouse!=0){ if(!Sender.Click(a.Mouse)) return "Windows blocked the click"; } else if(a.Keys!=null&&!Sender.Keys(a.Keys)) return "Windows blocked the key press"; return null; } catch(Exception e){ return e.Message; } }
  void Seen(int code,string err){ var b=Remote.All.FirstOrDefault(x=>x.Code==code); if(lit!=null&&!test.Checked){ lit.BackColor=Page; lit.ForeColor=Ink; lit=null; }
    if(b==null){ Say("Unknown button, code "+code.ToString("X")+".",Bad); return; } lit=names[b.Id]; lit.BackColor=Good; lit.ForeColor=Color.White;
    if(test.Checked){ tried.Add(b.Id); var miss=Remote.All.Where(x=>!tried.Contains(x.Id)).Select(x=>x.Name).ToArray();
      Say(err!=null?b.Name+": "+err:miss.Length==0?"All "+Remote.All.Length+" buttons work! Untick test mode to use your layout.":tried.Count+" of "+Remote.All.Length+" work."+(miss.Length<=4?" Left: "+string.Join(", ",miss):""),err==null?Good:Bad); return; }
    Say(err==null?b.Name+": "+boxes[b.Id].Text:b.Name+": "+err,err==null?Good:Bad); }
  void Say(string t, Color c){ status.Text=t; status.ForeColor=c; }
  void SetAuto(){ if(loading) return; try { if(auto.Checked) Microsoft.Win32.Registry.SetValue(RunKey,"FireRemote","\""+Application.ExecutablePath+"\" --tray"); else using(var k=Microsoft.Win32.Registry.CurrentUser.OpenSubKey(RunKey.Substring(18),true)) k.DeleteValue("FireRemote",false); Say(auto.Checked?"Will start with Windows.":"Won't start with Windows.",Good); } catch(Exception e){ Say("Could not change startup: "+e.Message,Bad); } }
  void Reveal(){ startHidden=false; Show(); WindowState=FormWindowState.Normal; Activate(); }
  protected override void SetVisibleCore(bool v){ if(startHidden){ if(!IsHandleCreated) CreateHandle(); v=false; } base.SetVisibleCore(v); }
  protected override void OnHandleCreated(EventArgs e){ base.OnHandleCreated(e); var r=new[]{ new RID{page=0xFF,usage=0,flags=0x20|0x100|0x2000,hwnd=Handle} };
    if(!RegisterRawInputDevices(r,1,(uint)Marshal.SizeOf(typeof(RID)))) Say("Could not listen for the remote (error "+Marshal.GetLastWin32Error()+").",Bad); }
  protected override void OnFormClosing(FormClosingEventArgs e){ ActiveControl=null; if(!quit&&e.CloseReason==CloseReason.UserClosing){ e.Cancel=true; Hide(); } else { tray.Visible=false; tick.Stop(); } base.OnFormClosing(e); }
  bool IsRemote(IntPtr d){ bool y; if(ours.TryGetValue(d,out y)) return y; uint n=512; var sb=new StringBuilder(512); GetRawInputDeviceInfo(d,0x20000007,sb,ref n); y=sb.ToString().IndexOf("VID&020171_PID&042F",StringComparison.OrdinalIgnoreCase)>=0; ours[d]=y; return y; }
  protected override void WndProc(ref Message m){
    if(m.Msg==0xFF){ uint n=0; GetRawInputData(m.LParam,0x10000003,null,ref n,24); if(n>=32&&n<65536){ var d=new byte[n]; if(GetRawInputData(m.LParam,0x10000003,d,ref n,24)==d.Length&&BitConverter.ToUInt32(d,0)==2&&IsRemote((IntPtr)BitConverter.ToInt64(d,8))){
        int size=BitConverter.ToInt32(d,24), cnt=BitConverter.ToInt32(d,28); for(int i=0;i<cnt&&32+(i+1)*size<=d.Length;i++) eng.Report(Remote.Decode(d,32+i*size,size),Environment.TickCount&0x7fffffff); } } }
    else if(m.Msg==0xFE){ ours.Clear(); eng.Reset(); }
    else if(m.Msg==ShowMsg&&ShowMsg!=0) Reveal();
    base.WndProc(ref m); }
  static Icon MakeIcon(){ using(var b=new Bitmap(32,32)) using(var g=Graphics.FromImage(b)){ g.SmoothingMode=System.Drawing.Drawing2D.SmoothingMode.AntiAlias; using(var p=new System.Drawing.Drawing2D.GraphicsPath()){ p.AddArc(9,1,14,14,180,180); p.AddArc(9,17,14,14,0,180); p.CloseFigure(); g.FillPath(new SolidBrush(Ink),p); }
      g.DrawEllipse(new Pen(Color.White,2),12,6,8,8); g.FillEllipse(Brushes.White,14,18,4,4); g.FillEllipse(Brushes.White,14,24,4,4); return Icon.FromHandle(b.GetHicon()); } }
  public void Shot(string f){ using(var b=new Bitmap(Width,Height)){ DrawToBitmap(b,new Rectangle(0,0,Width,Height)); b.Save(f); } }
  public void Feed(int code){ eng.Seen(code,null); }
}

static class Program {
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [STAThread] static int Main(string[] a){
    if(a.Length>1&&a[0]=="--selftest") return SelfTest(a[1]);
    SetProcessDPIAware(); Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
    if(a.Length>1&&a[0]=="--shot"){ Config.PathName=Path.Combine(Path.GetTempPath(),"fireremote_none.json"); var f=new MainForm(false,a.Contains("--test")); f.Shown+=delegate{ f.Feed(0x0200E9); if(a.Contains("--test")) foreach(var b in Remote.All.Take(17)) f.Feed(b.Code); Application.DoEvents(); f.Shot(a[1]); Environment.Exit(0); }; Application.Run(f); return 0; }
    bool first; using(var mx=new Mutex(true,"FireRemote.Single",out first)){ if(!first){ MainForm.PostMessage((IntPtr)0xFFFF,MainForm.ShowMsg,IntPtr.Zero,IntPtr.Zero); return 0; }
      Application.Run(new MainForm(a.Contains("--tray"),a.Contains("--test"))); } return 0; }

  static int SelfTest(string file){ var o=new List<string>(); int bad=0; Action<string,bool> T=(n,ok)=>{ if(!ok) bad++; o.Add((ok?"ok    ":"FAIL  ")+n); };
    Func<string,int> D=h=>{ var b=h.Split(' ').Select(x=>Convert.ToByte(x,16)).ToArray(); return Remote.Decode(b,0,b.Length); };
    var want=new Dictionary<string,string>{{"ef 01 52 00","up"},{"ef 01 51 00","down"},{"ef 01 50 00","left"},{"ef 01 4f 00","right"},{"ef 01 58 00","center"},{"ef 01 f1 00","back"},{"ef 01 66 00","power"},{"ef 02 23 02","home"},{"ef 02 40 00","menu"},{"ef 02 b4 00","rewind"},{"ef 02 cd 00","play"},{"ef 02 b3 00","forward"},{"ef 02 e9 00","volup"},{"ef 02 ea 00","voldown"},{"ef 02 e2 00","mute"},{"ef 02 21 02","alexa"},{"ef a1 00 00","app1"},{"ef a2 00 00","app2"},{"ef a3 00 00","app3"},{"ef a4 00 00","app4"}};
    T("all "+want.Count+" buttons decode",want.Count==Remote.All.Length&&want.All(k=>{ var b=Remote.All.FirstOrDefault(x=>x.Code==D(k.Key)); return b!=null&&b.Id==k.Value; }));
    T("release and foreign reports",D("ef 00 00 00")==0&&D("f0 01 02 03")==-1&&D("ef 01")==-1);
    string e; T("defaults and presets all understood",Remote.All.All(b=>Actions.Parse(b.Default,out e)!=null)&&Enumerable.Range(0,Actions.Presets.GetLength(0)).All(i=>Actions.Parse(Actions.Presets[i,0],out e)!=null));
    var s=Actions.Parse("Ctrl + Shift+T",out e); T("shortcut",s!=null&&s.Keys.SequenceEqual(new ushort[]{0x11,0x10,0x54})&&!s.Repeat); T("bad text rejected",Actions.Parse("ctrl+banana",out e)==null&&e.Contains("banana")&&Actions.Parse("open ",out e)==null);
    foreach(var w0 in new[]{"previous track","next track","windows key","Right click","Next","previous"}){ var w1=w0; var x=Actions.Parse(w1,out e); T("understands '"+w1+"'",x!=null&&(x.Keys!=null||x.Mouse==8)); }
    T("voice control",Actions.Parse("Voice control",out e).Voice);
    T("website and path",Actions.Parse("https://x.com",out e).Open=="https://x.com"&&Actions.Parse("open \"C:\\a b.exe\"",out e).Open=="C:\\a b.exe");
    int runs=0; var vol=new Act{Keys=new ushort[]{0xAF},Repeat=true}; var once=new Act{Keys=new ushort[]{0x46}}; var g=new Engine{Lookup=c=>c==1?vol:c==2?once:null,Run=x=>{runs++;return null;}};
    g.Report(1,0); g.Report(0,100); g.Tick(1000); T("tap runs once",runs==1); runs=0; g.Report(1,0); for(int t=0;t<=1000;t+=15) g.Tick(t); T("hold repeats ("+runs+" in 1 s)",runs>=6&&runs<=9); g.Report(0,1001); int r0=runs; g.Tick(5000); T("release stops repeat",runs==r0);
    runs=0; g.Report(2,0); g.Report(2,10); g.Tick(3000); T("no repeat for one-shot keys",runs==1); g.Report(0,1); runs=0; g.Report(1,0); for(int t=0;t<=60000;t+=15) g.Tick(t); int cap=runs; g.Tick(70000); T("lost release can't run forever",cap<180&&runs==cap); g.Reset(); g.Paused=true; runs=0; g.Report(1,0); T("paused does nothing",runs==0);
    Config.PathName=Path.Combine(Path.GetTempPath(),"fireremote_test_"+Process.GetCurrentProcess().Id,"config.json"); var cf=new Config(); cf.Map["up"]="open https://a.b/?q=\"x\""; cf.Save(); cf.Save(); string w; T("settings survive a restart",Config.Load(out w).Map["up"]==cf.Map["up"]&&w==null);
    File.WriteAllText(Config.PathName,"{oops"); T("damaged settings are kept and reported",Config.Load(out w).Map["up"]=="Up arrow"&&w!=null&&File.Exists(Config.PathName+".unreadable")); Directory.Delete(Path.GetDirectoryName(Config.PathName),true);
    T("Windows accepts a sent key (F24)",Sender.Keys(new ushort[]{0x87}));
    o.Add(bad==0?"ALL PASSED":bad+" FAILED"); File.WriteAllLines(file,o.ToArray()); return bad; }
}

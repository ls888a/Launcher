// 快捷启动面板 - 单文件 WinForms 程序
// 编译：csc /target:winexe /codepage:65001 ...
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Net;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Resources;
using System.Windows.Forms;
using Microsoft.Win32;

// ---- 文件属性（资源管理器「属性 → 详细信息」里显示的那些） ----
// 版本号要和 Updater.CurrentVersion 保持一致，build.ps1 里会做一次校验
[assembly: AssemblyTitle("Launcher")]
[assembly: AssemblyDescription("Launcher")]
[assembly: AssemblyProduct("Launcher")]
[assembly: AssemblyCompany("LS Studio")]
[assembly: AssemblyCopyright("LS Studio Copyright © 2026")]
[assembly: AssemblyFileVersion("1.0.9.0")]
[assembly: AssemblyVersion("1.0.3.0")]
[assembly: NeutralResourcesLanguage("zh-CN")]
[assembly: ComVisible(false)]

namespace ShortcutPanel
{
    // ======================= 主题 =======================
    internal static class Theme
    {
        public static bool Dark;

        public static Color Bg;
        public static Color Card;
        public static Color Border;
        public static Color Text;
        public static Color SubText;
        public static Color Accent;
        public static Color AccentSoft;
        public static Color HoverBg;
        public static Color Line;
        public static Color Shadow;
        public static Color ScrollThumb;
        public static Color SearchBg;

        public static void Set(bool dark)
        {
            Dark = dark;
            if (dark)
            {
                Bg = Color.FromArgb(30, 32, 36);
                Card = Color.FromArgb(44, 47, 52);
                Border = Color.FromArgb(62, 66, 72);
                Text = Color.FromArgb(230, 232, 235);
                SubText = Color.FromArgb(140, 146, 155);
                Accent = Color.FromArgb(74, 141, 255);
                AccentSoft = Color.FromArgb(38, 54, 84);
                HoverBg = Color.FromArgb(50, 53, 59);
                Line = Color.FromArgb(52, 55, 61);
                Shadow = Color.FromArgb(120, 0, 0, 0);
                ScrollThumb = Color.FromArgb(120, 150, 156, 166);
                SearchBg = Color.FromArgb(50, 53, 59);
            }
            else
            {
                Bg = Color.FromArgb(246, 247, 249);
                Card = Color.White;
                Border = Color.FromArgb(226, 229, 234);
                Text = Color.FromArgb(43, 46, 52);
                SubText = Color.FromArgb(146, 151, 161);
                Accent = Color.FromArgb(43, 106, 246);
                AccentSoft = Color.FromArgb(235, 241, 255);
                HoverBg = Color.FromArgb(238, 241, 246);
                Line = Color.FromArgb(232, 235, 240);
                Shadow = Color.FromArgb(36, 0, 0, 0);
                ScrollThumb = Color.FromArgb(96, 140, 146, 156);
                SearchBg = Color.White;
            }
        }

        static Theme() { Set(false); }
    }

    // ======================= 绘图工具 =======================
    internal static class DrawUtil
    {
        public static GraphicsPath Round(Rectangle r, int radius)
        {
            GraphicsPath p = new GraphicsPath();
            if (radius <= 0) { p.AddRectangle(r); return p; }
            int d = radius * 2;
            if (d > r.Width) d = r.Width;
            if (d > r.Height) d = r.Height;
            p.AddArc(r.X, r.Y, d, d, 180, 90);
            p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        public static void SetDoubleBuffered(Control c)
        {
            try
            {
                PropertyInfo pi = typeof(Control).GetProperty("DoubleBuffered", BindingFlags.Instance | BindingFlags.NonPublic);
                if (pi != null) pi.SetValue(c, true, null);
            }
            catch { }
        }
    }

    // ======================= 图标提取 =======================
    internal static class IconHelper
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct SIZE
        {
            public int cx;
            public int cy;
            public SIZE(int w, int h) { cx = w; cy = h; }
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct SHFILEINFO
        {
            public IntPtr hIcon;
            public int iIcon;
            public uint dwAttributes;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
            public string szDisplayName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)]
            public string szTypeName;
        }

        [ComImport]
        [Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b")]
        [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IShellItemImageFactory
        {
            [PreserveSig]
            int GetImage(SIZE size, int flags, out IntPtr phbm);
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
        private static extern void SHCreateItemFromParsingName(
            [MarshalAs(UnmanagedType.LPWStr)] string pszPath,
            IntPtr pbc,
            [MarshalAs(UnmanagedType.LPStruct)] Guid riid,
            [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory ppv);

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr SHGetFileInfo(string pszPath, uint dwFileAttributes,
            ref SHFILEINFO psfi, uint cbFileInfo, uint uFlags);

        [DllImport("gdi32.dll")]
        private static extern bool DeleteObject(IntPtr hObject);

        [DllImport("user32.dll")]
        private static extern bool DestroyIcon(IntPtr hIcon);

        [DllImport("gdi32.dll")]
        private static extern int GetObject(IntPtr hObject, int nCount, ref BITMAP lpObject);

        [DllImport("gdi32.dll")]
        private static extern int GetDIBits(IntPtr hdc, IntPtr hbm, uint start, uint cLines,
            byte[] lpvBits, ref BITMAPINFO lpbmi, uint usage);

        [DllImport("user32.dll")]
        private static extern IntPtr GetDC(IntPtr hWnd);

        [DllImport("user32.dll")]
        private static extern IntPtr WindowFromPoint(POINT p);

        [StructLayout(LayoutKind.Sequential)]
        private struct POINT { public int X; public int Y; }

        [DllImport("user32.dll")]
        private static extern int ReleaseDC(IntPtr hWnd, IntPtr hDC);

        [StructLayout(LayoutKind.Sequential)]
        private struct BITMAP
        {
            public int bmType;
            public int bmWidth;
            public int bmHeight;
            public int bmWidthBytes;
            public ushort bmPlanes;
            public ushort bmBitsPixel;
            public IntPtr bmBits;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct BITMAPINFOHEADER
        {
            public uint biSize;
            public int biWidth;
            public int biHeight;
            public ushort biPlanes;
            public ushort biBitCount;
            public uint biCompression;
            public uint biSizeImage;
            public int biXPelsPerMeter;
            public int biYPelsPerMeter;
            public uint biClrUsed;
            public uint biClrImportant;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct BITMAPINFO
        {
            public BITMAPINFOHEADER bmiHeader;
            public uint bmiColors;
        }

        private const uint SHGFI_ICON = 0x000000100;
        private const uint SHGFI_LARGEICON = 0x000000000;
        private const uint SHGFI_SHELLICONSIZE = 0x000000004;

        // SIIGBF_RESIZETOFIT=0x00, SIIGBF_BIGGERSIZEOK=0x01, SIIGBF_ICONONLY=0x04
        private const int SIIGBF_BIGGERSIZEOK = 0x01;
        private const int SIIGBF_ICONONLY = 0x04;

        // ================= Store 应用（UWP）图标 =================
        // 外壳对 UWP 快捷方式只给一个"带底板的小方块"，放到面板里就是一块深灰。
        // 所以直接去安装包 Assets 里找它自己的高清 logo。
        private static readonly object _uwpLock = new object();
        private static Dictionary<string, string> _uwpDirs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        private static Dictionary<string, string> _uwpPngs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        private static Bitmap FromUwp(string lnkPath, int px)
        {
            string png = FindUwpLogo(lnkPath);
            if (png == null) return null;
            return LoadPng(png, px);
        }

        // AppsFolder 枚举出来的条目没有 .lnk，只能按 AUMID 里的包名去找 logo
        public static Bitmap GetUwpIcon(string aumid, int px)
        {
            if (string.IsNullOrEmpty(aumid)) return null;

            string pfn = aumid;
            int bang = pfn.IndexOf('!');
            if (bang > 0) pfn = pfn.Substring(0, bang);

            try
            {
                string root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "WindowsApps");
                if (!Directory.Exists(root)) return null;

                string pick = null;
                string[] all = RegistryPackages();
                for (int i = 0; i < all.Length; i++)
                {
                    if (!all[i].StartsWith(pfn + "_", StringComparison.OrdinalIgnoreCase)) continue;
                    if (pick == null || string.Compare(all[i], pick, StringComparison.OrdinalIgnoreCase) > 0) pick = all[i];
                }
                if (pick == null) return null;

                string dir = Path.Combine(root, pick);
                if (!Directory.Exists(dir)) return null;

                string png = PickUwpPng(dir);
                if (png == null) return null;
                return LoadPng(png, px);
            }
            catch { return null; }
        }

        private static Bitmap LoadPng(string png, int px)
        {
            Bitmap src = null;
            try
            {
                byte[] data = File.ReadAllBytes(png);
                using (MemoryStream ms = new MemoryStream(data))
                using (Bitmap raw = new Bitmap(ms))
                    src = new Bitmap(raw);
            }
            catch { return null; }
            if (src == null) return null;

            Bitmap body = StripPlate(src);
            if (body == null) body = src;

            Bitmap norm = Normalize(body);
            Bitmap dst = ScaleTo(norm, px);

            if (!ReferenceEquals(norm, body)) norm.Dispose();
            if (!ReferenceEquals(body, src)) body.Dispose();
            src.Dispose();
            return dst;
        }

        // 包里的 logo 常常是"一整块底板 + 中间一个小图形"，在 48px 里就是一块灰。
        // 这里认掉底板（深色或彩色才处理，近白的不动），把中央图形留成透明底。
        private static Bitmap StripPlate(Bitmap src)
        {
            try
            {
                int w = src.Width;
                int h = src.Height;
                if (w < 24 || h < 24) return null;

                Bitmap work = new Bitmap(w, h, PixelFormat.Format32bppArgb);
                using (Graphics g = Graphics.FromImage(work))
                {
                    g.InterpolationMode = InterpolationMode.NearestNeighbor;
                    g.DrawImage(src, new Rectangle(0, 0, w, h));
                }

                byte[] buf = new byte[w * h * 4];
                BitmapData bd = work.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try { Marshal.Copy(bd.Scan0, buf, 0, buf.Length); }
                finally { work.UnlockBits(bd); }

                // 四角 + 四边中点投票，足够一致才认为是底板
                int[] xs = new int[] { 1, w - 2, 1, w - 2, w / 2, w / 2, 1, w - 2 };
                int[] ys = new int[] { 1, 1, h - 2, h - 2, 1, h - 2, h / 2, h / 2 };
                int br = 0, bg = 0, bb = 0, bestCount = 0;
                for (int i = 0; i < 8; i++)
                {
                    int o = ys[i] * w * 4 + xs[i] * 4;
                    int r = buf[o], gg = buf[o + 1], b = buf[o + 2];
                    int cnt = 0;
                    for (int j = 0; j < 8; j++)
                    {
                        int p = ys[j] * w * 4 + xs[j] * 4;
                        if (Math.Abs(buf[p] - r) + Math.Abs(buf[p + 1] - gg) + Math.Abs(buf[p + 2] - b) < 24) cnt++;
                    }
                    if (cnt > bestCount) { bestCount = cnt; br = r; bg = gg; bb = b; }
                }
                if (bestCount < 7) { work.Dispose(); return null; }

                int lum = (br * 299 + bg * 587 + bb * 114) / 1000;
                if (lum > 200) { work.Dispose(); return null; }   // 近白底板保持原样

                Bitmap clean = new Bitmap(w, h, PixelFormat.Format32bppArgb);
                BitmapData bd2 = clean.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
                byte[] dst = new byte[w * h * 4];
                long vis = 0;
                try
                {
                    int total = w * h / 300;   // 留白太多说明判断错了
                    for (int i = 0; i < buf.Length; i += 4)
                    {
                        int d = Math.Abs(buf[i] - br) + Math.Abs(buf[i + 1] - bg) + Math.Abs(buf[i + 2] - bb);
                        int a;
                        if (d >= 90) a = 255;
                        else if (d <= 30) a = 0;
                        else a = (d - 30) * 255 / 60;

                        dst[i] = buf[i];
                        dst[i + 1] = buf[i + 1];
                        dst[i + 2] = buf[i + 2];
                        dst[i + 3] = (byte)a;
                        if (a > 90) vis++;
                    }
                    if (vis < total) { work.Dispose(); clean.Dispose(); return null; }

                    Marshal.Copy(dst, 0, bd2.Scan0, dst.Length);
                }
                finally { clean.UnlockBits(bd2); }

                work.Dispose();
                return clean;
            }
            catch { return null; }
        }

        private static Bitmap ScaleTo(Bitmap src, int px)
        {
            Bitmap dst = new Bitmap(px, px, PixelFormat.Format32bppArgb);
            using (Graphics g = Graphics.FromImage(dst))
            {
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                g.SmoothingMode = SmoothingMode.HighQuality;
                g.Clear(Color.Transparent);
                using (ImageAttributes ia = new ImageAttributes())
                {
                    ia.SetWrapMode(WrapMode.TileFlipXY);
                    g.DrawImage(src, new Rectangle(0, 0, px, px), 0, 0, src.Width, src.Height,
                        GraphicsUnit.Pixel, ia);
                }
            }
            return dst;
        }

        // WindowsApps 根目录普通用户枚举不了，但里面的包目录是可以进的，
        // 所以靠快捷方式里写着的完整目录名直接进，进不去再查注册表里的包名。
        private static readonly object _pkgLock = new object();
        private static string[] _regPkgs;

        private static string[] RegistryPackages()
        {
            lock (_pkgLock)
            {
                if (_regPkgs == null)
                {
                    try
                    {
                        using (Microsoft.Win32.RegistryKey k = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(
                            @"SOFTWARE\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages"))
                            _regPkgs = (k != null) ? k.GetSubKeyNames() : new string[0];
                    }
                    catch { _regPkgs = new string[0]; }
                }
                return _regPkgs;
            }
        }

        private static Dictionary<string, bool> _uwpFlag = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);

        private static bool IsUwpShortcut(string lnkPath)
        {
            lock (_uwpLock) { bool v; if (_uwpFlag.TryGetValue(lnkPath, out v)) return v; }
            bool r = false;
            try
            {
                string ascii = Encoding.ASCII.GetString(File.ReadAllBytes(lnkPath));
                r = ascii.IndexOf("WindowsApps\\", StringComparison.OrdinalIgnoreCase) >= 0
                    || ascii.IndexOf("_8wekyb3d8bbwe", StringComparison.OrdinalIgnoreCase) >= 0
                    || ascii.IndexOf("!App", StringComparison.OrdinalIgnoreCase) >= 0;
            }
            catch { }
            lock (_uwpLock) _uwpFlag[lnkPath] = r;
            return r;
        }

        private static List<string> PackageNamesFromText(string text)
        {
            List<string> list = new List<string>();
            int i = 0;
            while (true)
            {
                i = text.IndexOf("WindowsApps\\", i, StringComparison.OrdinalIgnoreCase);
                if (i < 0) break;
                i += 12;
                int e = i;
                while (e < text.Length)
                {
                    char c = text[e];
                    if (c < 33 || c > 126) break;
                    if (c == '\\' || c == '/' || c == '"' || c == ':' || c == '*' || c == '?' || c == '<' || c == '>' || c == '|') break;
                    e++;
                }
                if (e > i)
                {
                    string name = text.Substring(i, e - i).TrimEnd('.');
                    if (name.Length > 4 && !list.Contains(name)) list.Add(name);
                }
                i = e;
            }
            return list;
        }

        private static List<string> Pfns(string text)
        {
            List<string> list = new List<string>();
            System.Text.RegularExpressions.Regex re =
                new System.Text.RegularExpressions.Regex("[A-Za-z0-9][A-Za-z0-9.\\-]*_[a-z0-9]{13}");
            foreach (System.Text.RegularExpressions.Match m in re.Matches(text))
                if (!list.Contains(m.Value)) list.Add(m.Value);
            return list;
        }

        private static string FindUwpLogo(string lnkPath)
        {
            string logo;
            lock (_uwpLock) if (_uwpPngs.TryGetValue(lnkPath, out logo)) return string.IsNullOrEmpty(logo) ? null : logo;

            string found = null;
            try
            {
                string pf = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
                string root = Path.Combine(pf, "WindowsApps");
                if (!Directory.Exists(root)) root = null;

                if (root != null)
                {
                    byte[] raw = File.ReadAllBytes(lnkPath);
                    string ascii = Encoding.ASCII.GetString(raw);
                    string uni = Encoding.Unicode.GetString(raw);

                    List<string> names = PackageNamesFromText(ascii);
                    foreach (string s in PackageNamesFromText(uni)) if (!names.Contains(s)) names.Add(s);

                    foreach (string name in names)
                    {
                        string dir = Path.Combine(root, name);
                        if (!Directory.Exists(dir)) continue;
                        found = PickUwpPng(dir);
                        if (found != null) break;
                    }

                    // 只写了"包名_发行商"的，用注册表里的完整包名补齐版本号
                    if (found == null)
                    {
                        List<string> pfns = Pfns(ascii);
                        foreach (string s in Pfns(uni)) if (!pfns.Contains(s)) pfns.Add(s);
                        string[] all = RegistryPackages();
                        foreach (string pfn in pfns)
                        {
                            string pick = null;
                            for (int i = 0; i < all.Length; i++)
                            {
                                if (!all[i].StartsWith(pfn + "_", StringComparison.OrdinalIgnoreCase)) continue;
                                if (pick == null || string.Compare(all[i], pick, StringComparison.OrdinalIgnoreCase) > 0) pick = all[i];
                            }
                            if (pick == null) continue;
                            string dir = Path.Combine(root, pick);
                            if (!Directory.Exists(dir)) continue;
                            found = PickUwpPng(dir);
                            if (found != null) break;
                        }
                    }
                }
            }
            catch { }
            lock (_uwpLock) _uwpPngs[lnkPath] = found;
            return found;
        }

        // 在同一堆 logo 里挑最合适的一张：方形、尺寸越大越好、无底板优先
        private static string PickUwpPng(string pkg)
        {
            string best = null;
            int bestScore = -1;
            string[] dirs = new string[] { Path.Combine(pkg, "Assets"), pkg };
            foreach (string d in dirs)
            {
                if (!Directory.Exists(d)) continue;
                string[] files;
                try { files = Directory.GetFiles(d, "*.png"); }
                catch { continue; }
                foreach (string f in files)
                {
                    string n = Path.GetFileName(f).ToLowerInvariant();
                    if (n.IndexOf("wide") >= 0 || n.IndexOf("large") >= 0 || n.IndexOf("store") >= 0) continue;
                    if (n.IndexOf("splash") >= 0 || n.IndexOf("badge") >= 0 || n.IndexOf("lock") >= 0) continue;

                    int s;
                    if (n.IndexOf("square44x44logo") >= 0) s = 100;
                    else if (n.IndexOf("square150x150logo") >= 0) s = 60;
                    else if (n.IndexOf("square71x71logo") >= 0) s = 40;
                    else continue;

                    if (n.IndexOf("altform-unplated") >= 0) s += 20;
                    if (n.IndexOf("targetsize-256") >= 0) s += 16;
                    else if (n.IndexOf("targetsize-192") >= 0) s += 14;
                    else if (n.IndexOf("targetsize-128") >= 0) s += 12;
                    else if (n.IndexOf("scale-400") >= 0) s += 10;
                    else if (n.IndexOf("scale-200") >= 0) s += 8;

                    if (s > bestScore) { bestScore = s; best = f; }
                }
            }
            return best;
        }

        private static Bitmap FromShell(string path, int px)
        {
            Bitmap bmp = null;
            try
            {
                Guid iid = new Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b");
                IShellItemImageFactory f = null;
                SHCreateItemFromParsingName(path, IntPtr.Zero, iid, out f);
                if (f != null)
                {
                    IntPtr hbm = IntPtr.Zero;
                    int hr = f.GetImage(new SIZE(px, px), SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK, out hbm);
                    if (hr == 0 && hbm != IntPtr.Zero)
                    {
                        bmp = FromHBitmap(hbm);
                        DeleteObject(hbm);
                    }
                    Marshal.ReleaseComObject(f);
                }
            }
            catch { bmp = null; }
            return bmp;
        }

        // 不透明内容在画布中的边长占比：用来识别"图标很小、周围一圈透明留白"的情况
        private static float ContentRatio(Bitmap bmp)
        {
            if (bmp == null) return 0f;
            try
            {
                int w = bmp.Width;
                int h = bmp.Height;
                if (w <= 0 || h <= 0) return 0f;
                byte[] buf = new byte[w * h * 4];
                BitmapData bd = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try { Marshal.Copy(bd.Scan0, buf, 0, buf.Length); }
                finally { bmp.UnlockBits(bd); }

                int x0 = w, y0 = h, x1 = -1, y1 = -1;
                for (int y = 0; y < h; y++)
                {
                    int row = y * w * 4;
                    for (int x = 0; x < w; x++)
                    {
                        if (buf[row + x * 4 + 3] > 90)
                        {
                            if (x < x0) x0 = x;
                            if (x > x1) x1 = x;
                            if (y < y0) y0 = y;
                            if (y > y1) y1 = y;
                        }
                    }
                }
                if (x1 < 0) return 0f;
                float cw = x1 - x0 + 1;
                float ch = y1 - y0 + 1;
                return Math.Min(cw / w, ch / h);
            }
            catch { return 1f; }
        }

        public static Bitmap Get(string path, int px)
        {
            Bitmap b = GetReal(path, px);
            if (b == null) b = Placeholder(px);
            return b;
        }

        // 只认真图标：取不到就返回 null，绝不拿占位图冒充
        public static Bitmap GetReal(string path, int px)
        {
            bool isLnk = path != null && path.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase);
            bool uwp = false;

            // Store 应用先走包内 logo：外壳那个带底色的方块不能用
            if (isLnk)
            {
                Bitmap u = FromUwp(path, px);
                if (u != null) return u;
                uwp = IsUwpShortcut(path);
            }

            Bitmap bmp = FromShell(path, px);

            // 包读不到（权限等原因）时，外壳给的也是"一块底板 + 小图形"，照样把底板剥掉
            if (uwp)
            {
                Bitmap big = (bmp != null) ? bmp : FromShell(path, px * 2);
                if (big != null)
                {
                    Bitmap flat = StripPlate(big);
                    if (flat != null)
                    {
                        Bitmap n = Normalize(flat);
                        Bitmap s = ScaleTo(n, px);
                        if (!ReferenceEquals(n, flat)) n.Dispose();
                        flat.Dispose();
                        if (!ReferenceEquals(big, bmp)) big.Dispose();
                        if (bmp != null) bmp.Dispose();
                        return s;
                    }
                    if (!ReferenceEquals(big, bmp)) big.Dispose();
                }
            }

            // 大尺寸请求有时只拿到"小图标 + 大片透明留白"，换小尺寸再取一次，画质更好
            if (bmp != null && px > 48 && ContentRatio(bmp) < 0.62f)
            {
                Bitmap small = FromShell(path, px / 2);
                if (small != null && ContentRatio(small) > ContentRatio(bmp) + 0.15f)
                {
                    bmp.Dispose();
                    bmp = small;
                }
                else if (small != null)
                {
                    small.Dispose();
                }
            }

            if (bmp == null) bmp = Fallback(path, px);
            if (bmp == null) return null;
            return Normalize(bmp);
        }

        // 去掉多余的透明留白：让每个图标的可见部分都撑到画布九成左右，视觉大小才一致
        private static Bitmap Normalize(Bitmap src)
        {
            if (src == null) return null;
            try
            {
                int w = src.Width;
                int h = src.Height;
                if (w <= 0 || h <= 0) return src;

                byte[] buf = new byte[w * h * 4];
                BitmapData bd = src.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try { Marshal.Copy(bd.Scan0, buf, 0, buf.Length); }
                finally { src.UnlockBits(bd); }

                int x0 = w, y0 = h, x1 = -1, y1 = -1;
                for (int y = 0; y < h; y++)
                {
                    int row = y * w * 4;
                    for (int x = 0; x < w; x++)
                    {
                        if (buf[row + x * 4 + 3] > 90)
                        {
                            if (x < x0) x0 = x;
                            if (x > x1) x1 = x;
                            if (y < y0) y0 = y;
                            if (y > y1) y1 = y;
                        }
                    }
                }
                if (x1 < 0) return src;

                int cw = x1 - x0 + 1;
                int ch = y1 - y0 + 1;
                float ratio = Math.Min((float)cw / w, (float)ch / h);
                if (ratio >= 0.85f) return src;

                // 清掉几乎看不见的雾状底板，否则放大后会冒出一圈灰框
                for (int i = 0; i < buf.Length; i += 4)
                {
                    if (buf[i + 3] < 64) { buf[i] = 0; buf[i + 1] = 0; buf[i + 2] = 0; buf[i + 3] = 0; }
                }
                Bitmap clean = new Bitmap(w, h, PixelFormat.Format32bppArgb);
                BitmapData bd2 = clean.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
                try { Marshal.Copy(buf, 0, bd2.Scan0, buf.Length); }
                finally { clean.UnlockBits(bd2); }

                int size = w > h ? w : h;
                Bitmap dst = new Bitmap(size, size, PixelFormat.Format32bppArgb);
                using (Graphics g = Graphics.FromImage(dst))
                {
                    g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                    g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                    g.SmoothingMode = SmoothingMode.HighQuality;
                    g.Clear(Color.Transparent);
                    float k = Math.Min(size * 0.92f / cw, size * 0.92f / ch);
                    int dw = (int)Math.Round(cw * k);
                    int dh = (int)Math.Round(ch * k);
                    if (dw > size) dw = size;
                    if (dh > size) dh = size;
                    using (ImageAttributes ia = new ImageAttributes())
                    {
                        ia.SetWrapMode(WrapMode.TileFlipXY);
                        g.DrawImage(clean, new Rectangle((size - dw) / 2, (size - dh) / 2, dw, dh),
                            x0, y0, cw, ch, GraphicsUnit.Pixel, ia);
                    }
                }
                clean.Dispose();
                return dst;
            }
            catch { return src; }
        }

        private static Bitmap FromHBitmap(IntPtr hbm)
        {
            try
            {
                BITMAP bm = new BITMAP();
                if (GetObject(hbm, Marshal.SizeOf(typeof(BITMAP)), ref bm) == 0) return null;

                int w = bm.bmWidth;
                int h = Math.Abs(bm.bmHeight);
                if (w <= 0 || h <= 0) return null;

                BITMAPINFO bmi = new BITMAPINFO();
                bmi.bmiHeader.biSize = (uint)Marshal.SizeOf(typeof(BITMAPINFOHEADER));
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = 0;

                byte[] buf = new byte[w * h * 4];
                IntPtr hdc = GetDC(IntPtr.Zero);
                int lines = GetDIBits(hdc, hbm, 0, (uint)h, buf, ref bmi, 0);
                ReleaseDC(IntPtr.Zero, hdc);
                if (lines == 0) return null;

                // 某些图标没有 alpha 通道，GetDIBits 会给全 0，此时按不透明处理
                bool hasAlpha = false;
                for (int i = 3; i < buf.Length; i += 4)
                {
                    if (buf[i] != 0) { hasAlpha = true; break; }
                }
                if (!hasAlpha)
                {
                    for (int i = 3; i < buf.Length; i += 4) buf[i] = 255;
                }

                Bitmap bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb);
                Rectangle rect = new Rectangle(0, 0, w, h);
                BitmapData bd = bmp.LockBits(rect, ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
                try { Marshal.Copy(buf, 0, bd.Scan0, buf.Length); }
                finally { bmp.UnlockBits(bd); }
                return bmp;
            }
            catch { return null; }
        }

        private static Bitmap Fallback(string path, int px)
        {
            try
            {
                SHFILEINFO shfi = new SHFILEINFO();
                IntPtr hr = SHGetFileInfo(path, 0, ref shfi, (uint)Marshal.SizeOf(typeof(SHFILEINFO)),
                    SHGFI_ICON | SHGFI_LARGEICON | SHGFI_SHELLICONSIZE);
                if (hr == IntPtr.Zero || shfi.hIcon == IntPtr.Zero) return null;
                Bitmap bmp = null;
                try
                {
                    using (Icon ic = Icon.FromHandle(shfi.hIcon))
                    {
                        bmp = new Bitmap(px, px, PixelFormat.Format32bppArgb);
                        using (Graphics g = Graphics.FromImage(bmp))
                        {
                            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                            g.Clear(Color.Transparent);
                            int s = Math.Min(px, (int)(px * 0.9f));
                            g.DrawIcon(ic, new Rectangle((px - s) / 2, (px - s) / 2, s, s));
                        }
                    }
                }
                finally { DestroyIcon(shfi.hIcon); }
                return bmp;
            }
            catch { return null; }
        }

        public static Bitmap Placeholder(int px)
        {
            Bitmap bmp = new Bitmap(px, px, PixelFormat.Format32bppArgb);
            using (Graphics g = Graphics.FromImage(bmp))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.Clear(Color.Transparent);
                Rectangle r = new Rectangle(px / 10, px / 10, px - px / 5, px - px / 5);
                using (GraphicsPath p = DrawUtil.Round(r, px / 6))
                using (SolidBrush b = new SolidBrush(Color.FromArgb(232, 236, 242)))
                    g.FillPath(b, p);
                using (Pen pen = new Pen(Color.FromArgb(196, 203, 214), Math.Max(1.5f, px / 24f)))
                {
                    pen.StartCap = LineCap.Round;
                    pen.EndCap = LineCap.Round;
                    g.DrawRectangle(pen, r.X + px / 6, r.Y + px / 4, r.Width - px / 3, r.Height - px / 2);
                }
            }
            return bmp;
        }

        // ---------- 磁盘缓存：下次启动直接读图，跳过外壳调用 ----------
        public static string CacheFile(string cacheDir, string path, int px)
        {
            try
            {
                FileInfo fi = new FileInfo(path);
                string raw = path.ToLowerInvariant() + "|" + fi.LastWriteTimeUtc.Ticks + "|" + fi.Length + "|" + px;
                byte[] hash;
                using (System.Security.Cryptography.MD5 md5 = System.Security.Cryptography.MD5.Create())
                    hash = md5.ComputeHash(Encoding.UTF8.GetBytes(raw));
                StringBuilder sb = new StringBuilder();
                for (int i = 0; i < 8; i++) sb.Append(hash[i].ToString("x2"));
                return Path.Combine(cacheDir, sb.ToString() + ".png");
            }
            catch { return null; }
        }

        public static Bitmap LoadCached(string file)
        {
            try
            {
                if (file == null || !File.Exists(file)) return null;
                using (FileStream fs = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.Read))
                using (Bitmap tmp = new Bitmap(fs))
                    return new Bitmap(tmp);
            }
            catch { return null; }
        }

        public static void SaveCached(string file, Bitmap bmp)
        {
            try
            {
                if (file == null || bmp == null) return;
                string dir = Path.GetDirectoryName(file);
                if (dir != null && !Directory.Exists(dir)) Directory.CreateDirectory(dir);
                using (Bitmap clone = new Bitmap(bmp))
                    clone.Save(file, ImageFormat.Png);
            }
            catch { }
        }
    }

    // ======================= 数据 =======================
    internal class AppEntry
    {
        public string FilePath;
        public string FileName;
        public string DisplayName;
        public string Group;
        public bool Broken;
        // 来自系统开始菜单，只读（不能改名、归类、删除、拖拽）
        public bool SystemApp;
        // 商店应用（UWP）的 AppUserModelID，非空表示这条要用 shell:AppsFolder 启动
        public string Aumid;
    }

    internal class Config
    {
        public Rectangle Bounds = Rectangle.Empty;
        public int IconSize = 48;
        public string Folder = "Apps";
        public Dictionary<string, string> Names = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        public HashSet<string> Hidden = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        public List<string> Order = new List<string>();

        // 排序方式：manual（拖拽顺序）/ name / name_desc / type
        public string Sort = "manual";

        // ---------- 分类 ----------
        public bool Grouped = true;
        public List<string> Groups = new List<string>();
        public Dictionary<string, string> ItemGroup = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        public HashSet<string> Collapsed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        // 系统页面（开始菜单）的分类，单独存，不和自定义面板的 key 混在一起
        public Dictionary<string, string> SysGroup = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        // 系统页面视图：letter = 按首字母（像开始菜单的全部列表），group = 按分类
        public string SysView = "list";

        // 自定义面板（我的）视图，默认还是按分类
        public string MyView = "group";

        // ---------- 启动位置 ----------
        // remember / topleft / bottomleft / topright / bottomright / center
        public string StartPos = "bottom";

        // light / dark / system
        public string Theme = "system";

        // 打开方式：false = 双击打开，true = 单击打开（默认单击，像快速启动栏）
        public bool SingleClick = true;

        // 启动软件后，面板自动最小化到任务栏
        public bool MinimizeOnLaunch = true;

        // 开机自动启动（写 HKCU 的 Run 项）
        public bool AutoStart = false;
        // 贴边自动收起：拖到屏幕左右边缘时缩成一条，鼠标碰到再滑出来
        public bool EdgeHide = true;
        // 在任务栏通知区域（托盘）显示图标
        public bool TrayIcon = true;

        // 把「系统」页排到第一页，「我的」排第二
        public bool SysFirst = false;

        // ---------- 联网更新 ----------
        // 启动时静默检查一次新版本
        public bool AutoUpdate = true;
        // GitHub 仓库 owner/repo，从 releases/latest 取版本和 exe
        public string UpdateRepo = Updater.DefaultRepo;
        // 更新源：github / gitee（国内直连更稳）
        public string UpdateSource = "github";
        // 自定义更新接口（可留空）。支持 {repo} 占位，用来接自建更新服务或内网测试
        public string UpdateApi = "";
        // 用户点过"以后再说"的版本，静默检查时不再提示
        public string SkipUpdate = "";

        public static readonly string[] DefaultGroups = { "聊天", "AI", "编程", "下载", "通讯", "网络", "系统", "办公", "设计", "影音", "工具", "其他" };

        // 历史版本的默认分类，读到这些就自动换成新的（用户自己加过的分类不动）
        private static readonly string[][] OldDefaultGroups = {
            new string[] { "聊天", "通讯", "编程", "网络", "影音", "工具", "其他" },
            new string[] { "聊天", "AI", "编程", "下载", "通讯", "网络", "系统", "办公", "影音", "工具", "其他" }
        };

        public void EnsureGroups()
        {
            if (Groups.Count == 0) { Groups.AddRange(DefaultGroups); return; }
            foreach (string[] old in OldDefaultGroups)
            {
                if (Groups.Count != old.Length || !SameList(Groups, old)) continue;
                Groups.Clear();
                Groups.AddRange(DefaultGroups);
                return;
            }
        }

        private static bool SameList(List<string> a, string[] b)
        {
            for (int i = 0; i < b.Length; i++)
                if (!string.Equals((a[i] ?? "").Trim(), b[i], StringComparison.OrdinalIgnoreCase)) return false;
            return true;
        }

        public void AddGroup(string name)
        {
            EnsureGroups();
            if (name == null) return;
            name = name.Trim();
            if (name.Length == 0) return;
            foreach (string g in Groups)
                if (string.Equals(g, name, StringComparison.OrdinalIgnoreCase)) return;
            Groups.Add(name);
        }

        public static Config Load(string path)
        {
            Config c = new Config();
            if (!File.Exists(path)) { c.EnsureGroups(); return c; }
            try
            {
                string[] lines = File.ReadAllLines(path, Encoding.UTF8);
                foreach (string raw in lines)
                {
                    string line = raw.Trim();
                    if (line.Length == 0 || line.StartsWith("#")) continue;

                    if (line.StartsWith("window="))
                    {
                        string[] a = line.Substring(7).Split(',');
                        if (a.Length == 4)
                        {
                            int x, y, w, h;
                            if (int.TryParse(a[0], out x) && int.TryParse(a[1], out y) &&
                                int.TryParse(a[2], out w) && int.TryParse(a[3], out h))
                                c.Bounds = new Rectangle(x, y, w, h);
                        }
                    }
                    else if (line.StartsWith("iconsize="))
                    {
                        int v;
                        if (int.TryParse(line.Substring(9).Trim(), out v) && v >= 24 && v <= 96) c.IconSize = v;
                    }
                    else if (line.StartsWith("folder="))
                    {
                        string v = line.Substring(7).Trim();
                        if (v.Length > 0) c.Folder = v;
                    }
                    else if (line.StartsWith("grouped="))
                    {
                        c.Grouped = line.Substring(8).Trim() != "0";
                    }
                    else if (line.StartsWith("startpos="))
                    {
                        string v = line.Substring(9).Trim().ToLowerInvariant();
                        if (v.Length > 0) c.StartPos = v;
                    }
                    else if (line.StartsWith("theme="))
                    {
                        string v = line.Substring(6).Trim().ToLowerInvariant();
                        if (v.Length > 0) c.Theme = v;
                    }
                    else if (line.StartsWith("open="))
                    {
                        string v = line.Substring(5).Trim().ToLowerInvariant();
                        c.SingleClick = (v == "single" || v == "click" || v == "1");
                    }
                    else if (line.StartsWith("minlaunch="))
                    {
                        c.MinimizeOnLaunch = line.Substring(10).Trim() != "0";
                    }
                    else if (line.StartsWith("autostart="))
                    {
                        c.AutoStart = line.Substring(10).Trim() != "0";
                    }
                    else if (line.StartsWith("edgehide="))
                    {
                        c.EdgeHide = line.Substring(9).Trim() != "0";
                    }
                    else if (line.StartsWith("trayicon="))
                    {
                        c.TrayIcon = line.Substring(9).Trim() != "0";
                    }
                    else if (line.StartsWith("sysfirst="))
                    {
                        c.SysFirst = line.Substring(9).Trim() != "0";
                    }
                    else if (line.StartsWith("autoupdate="))
                    {
                        c.AutoUpdate = line.Substring(11).Trim() != "0";
                    }
                    else if (line.StartsWith("updaterepo="))
                    {
                        string v = line.Substring(11).Trim();
                        if (v.Length > 0) c.UpdateRepo = v;
                    }
                    else if (line.StartsWith("updatesource="))
                    {
                        string v = line.Substring(13).Trim().ToLowerInvariant();
                        if (v == "github" || v == "gitee") c.UpdateSource = v;
                    }
                    else if (line.StartsWith("updateapi="))
                    {
                        string v = line.Substring(10).Trim();
                        if (v.Length > 0) c.UpdateApi = v;
                    }
                    else if (line.StartsWith("skipupdate="))
                    {
                        c.SkipUpdate = line.Substring(11).Trim();
                    }
                    else if (line.StartsWith("sort="))
                    {
                        string v = line.Substring(5).Trim().ToLowerInvariant();
                        if (v == "manual" || v == "name" || v == "name_desc" || v == "type") c.Sort = v;
                    }
                    else if (line.StartsWith("groups="))
                    {
                        foreach (string g in line.Substring(7).Split(','))
                        {
                            string t = g.Trim();
                            if (t.Length > 0) c.AddGroup(t);
                        }
                    }
                    else if (line.StartsWith("collapsed|"))
                    {
                        string v = line.Substring(10).Trim();
                        if (v.Length > 0) c.Collapsed.Add(v);
                    }
                    else if (line.StartsWith("group|"))
                    {
                        string[] a = line.Split('|');
                        if (a.Length >= 3 && a[1].Length > 0 && a[2].Length > 0) c.ItemGroup[a[1]] = a[2];
                    }
                    else if (line.StartsWith("sysgroup|"))
                    {
                        string[] a = line.Split('|');
                        if (a.Length >= 3 && a[1].Length > 0 && a[2].Length > 0) c.SysGroup[a[1]] = a[2];
                    }
                    else if (line.StartsWith("sysview="))
                    {
                        string v = line.Substring(8).Trim().ToLowerInvariant();
                        if (v == "letter" || v == "group" || v == "grid" || v == "list") c.SysView = v;
                    }
                    else if (line.StartsWith("myview="))
                    {
                        string v = line.Substring(7).Trim().ToLowerInvariant();
                        if (v == "letter" || v == "group" || v == "grid" || v == "list") c.MyView = v;
                    }
                    else if (line.StartsWith("name|"))
                    {
                        int eq = line.IndexOf('=');
                        if (eq > 5) c.Names[line.Substring(5, eq - 5)] = line.Substring(eq + 1);
                    }
                    else if (line.StartsWith("hidden|"))
                    {
                        string v = line.Substring(7).Trim();
                        if (v.Length > 0) c.Hidden.Add(v);
                    }
                    else if (line.StartsWith("order|"))
                    {
                        string v = line.Substring(6).Trim();
                        if (v.Length > 0) c.Order.Add(v);
                    }
                }
            }
            catch { }
            c.EnsureGroups();
            return c;
        }

        public void Save(string path)
        {
            List<string> lines = new List<string>();
            lines.Add("# 快捷启动面板配置");
            if (!Bounds.IsEmpty)
                lines.Add(string.Format("window={0},{1},{2},{3}", Bounds.X, Bounds.Y, Bounds.Width, Bounds.Height));
            lines.Add("iconsize=" + IconSize);
            lines.Add("folder=" + Folder);
            lines.Add("grouped=" + (Grouped ? "1" : "0"));
            lines.Add("open=" + (SingleClick ? "single" : "double"));
            lines.Add("minlaunch=" + (MinimizeOnLaunch ? "1" : "0"));
            lines.Add("autostart=" + (AutoStart ? "1" : "0"));
            lines.Add("edgehide=" + (EdgeHide ? "1" : "0"));
            lines.Add("trayicon=" + (TrayIcon ? "1" : "0"));
            lines.Add("sysfirst=" + (SysFirst ? "1" : "0"));
            lines.Add("autoupdate=" + (AutoUpdate ? "1" : "0"));
            lines.Add("updaterepo=" + UpdateRepo);
            lines.Add("updatesource=" + UpdateSource);
            if (UpdateApi != null && UpdateApi.Length > 0) lines.Add("updateapi=" + UpdateApi);
            if (SkipUpdate != null && SkipUpdate.Length > 0) lines.Add("skipupdate=" + SkipUpdate);
            lines.Add("startpos=" + StartPos);
            lines.Add("theme=" + Theme);
            lines.Add("sort=" + Sort);
            EnsureGroups();
            lines.Add("groups=" + string.Join(",", Groups.ToArray()));
            foreach (string g in Collapsed)
                lines.Add("collapsed|" + g);
            foreach (KeyValuePair<string, string> kv in ItemGroup)
                lines.Add("group|" + kv.Key + "|" + kv.Value);
            foreach (KeyValuePair<string, string> kv in SysGroup)
                lines.Add("sysgroup|" + kv.Key + "|" + kv.Value);
            lines.Add("sysview=" + SysView);
            lines.Add("myview=" + MyView);
            foreach (KeyValuePair<string, string> kv in Names)
                lines.Add("name|" + kv.Key + "=" + kv.Value);
            foreach (string h in Hidden)
                lines.Add("hidden|" + h);
            foreach (string o in Order)
                lines.Add("order|" + o);
            try { File.WriteAllLines(path, lines.ToArray(), new UTF8Encoding(false)); }
            catch { }
        }
    }

    // ======================= 图标磁盘缓存（单个文件，不是文件夹） =======================
    internal static class IconStore
    {
        private const string Magic = "LIDAT1";
        public const int MaxItems = 400;
        public const string KeySuffix = "v4";

        // key = 路径 + 文件修改时间 + 文件大小 + 取图尺寸 + 取图程序版本（版本一变旧图自动作废）
        public static string MakeKey(string path, int px)
        {
            try
            {
                FileInfo fi = new FileInfo(path);
                return path.ToLowerInvariant() + "|" + fi.LastWriteTimeUtc.Ticks + "|" + fi.Length + "|" + px + "|" + KeySuffix;
            }
            catch
            {
                return path.ToLowerInvariant() + "|0|0|" + px + "|" + KeySuffix;
            }
        }

        private static string KeyPath(string key)
        {
            int i = key.IndexOf('|');
            return i > 0 ? key.Substring(0, i) : key;
        }

        public static Dictionary<string, byte[]> Load(string file)
        {
            Dictionary<string, byte[]> d = new Dictionary<string, byte[]>(StringComparer.OrdinalIgnoreCase);
            try
            {
                if (!File.Exists(file)) return d;
                using (FileStream fs = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
                using (BinaryReader br = new BinaryReader(fs, Encoding.UTF8))
                {
                    if (br.ReadString() != Magic) return d;
                    int n = br.ReadInt32();
                    if (n < 0 || n > 5000) return d;
                    for (int i = 0; i < n; i++)
                    {
                        string key = br.ReadString();
                        int len = br.ReadInt32();
                        if (len <= 0 || len > 4 * 1024 * 1024) break;
                        byte[] png = br.ReadBytes(len);
                        if (png.Length == len) d[key] = png;
                    }
                }
            }
            catch { d.Clear(); }
            return d;
        }

        // 只保留仍然有用的条目：路径还在、且总量不超过上限
        public static void Save(string file, Dictionary<string, byte[]> items, HashSet<string> keepPaths)
        {
            try
            {
                List<KeyValuePair<string, byte[]>> list = new List<KeyValuePair<string, byte[]>>();
                foreach (KeyValuePair<string, byte[]> kv in items)
                {
                    if (!kv.Key.EndsWith("|" + KeySuffix, StringComparison.OrdinalIgnoreCase)) continue;
                    if (keepPaths != null && !keepPaths.Contains(KeyPath(kv.Key))) continue;
                    list.Add(kv);
                }
                int start = Math.Max(0, list.Count - MaxItems);

                string tmp = file + ".tmp";
                using (FileStream fs = new FileStream(tmp, FileMode.Create, FileAccess.Write, FileShare.None))
                using (BinaryWriter bw = new BinaryWriter(fs, Encoding.UTF8))
                {
                    bw.Write(Magic);
                    bw.Write(list.Count - start);
                    for (int i = start; i < list.Count; i++)
                    {
                        bw.Write(list[i].Key);
                        bw.Write(list[i].Value.Length);
                        bw.Write(list[i].Value);
                    }
                }

                if (File.Exists(file))
                {
                    try { File.Replace(tmp, file, null); }
                    catch { File.Delete(file); File.Move(tmp, file); }
                }
                else File.Move(tmp, file);
            }
            catch { }
        }
    }

    // ======================= 自动归类 =======================
    internal static class GroupGuess
    {
        private static bool Hit(string s, params string[] keys)
        {
            for (int i = 0; i < keys.Length; i++)
                if (s.IndexOf(keys[i], StringComparison.OrdinalIgnoreCase) >= 0) return true;
            return false;
        }

        // 只看文件名，不去解析快捷方式目标，免得拖慢启动
        public static string Guess(string fileName)
        {
            string s = (fileName ?? "").ToLowerInvariant();

            if (Hit(s, "qq", "wechat", "weixin", "微信", "dingtalk", "钉钉", "telegram",
                       "discord", "whatsapp", "飞书", "lark", "skype", "yy", "聊天",
                       "会议", "meeting", "zoom", "kook")) return "聊天";

            // AI 助手/模型相关
            if (Hit(s, "豆包", "doubao", "chatgpt", "gpt", "copilot", "claude", "gemini",
                       "kimi", "通义", "文心", "元宝", "ollama", "comfyui", "midjourney",
                       "stable-diffusion", "sd-webui", "chatbox", "lmstudio", "大模型", "智能体")) return "AI";

            if (Hit(s, "code", "编程", "winhex", "hex", "block", "harness",
                       "git", "python", "idea", "pycharm", "sublime", "dev_", "notepad", "navicat",
                       "xshell", "putty", "studio", "编译器", "opencode", "串口调试助手")) return "编程";

            // 下载 / 网盘
            if (Hit(s, "迅雷", "thunder", "idm", "夸克", "网盘", "云盘", "115网盘", "天翼云",
                       "motrix", "aria2", "qbittorrent", "utorrent", "比特彗星", "bitcomet",
                       "下载", "磁力", "种子", "netdisk")) return "下载";

            if (Hit(s, "远程", "mstsc", "手机助手", "向日葵", "teamviewer", "anydesk", "易共享",
                       "蓝牙", "bluetooth", "串口", "serial", "投屏")) return "通讯";

            if (Hit(s, "wireshark", "tp-link", "tplink", "网络", "网速", "ping", "路由", "抓包",
                       "vpn", "fiddler", "代理", "加速器", "浏览器", "chrome", "firefox", "edge")) return "网络";

            // Windows 系统维护：设置、控制面板、优化、驱动、磁盘、固件
            if (Hit(s, "windows", "win11", "win10", "win7", "轻松设置", "winhance", "优化",
                       "驱动", "固件", "磁盘", "分区", "dism", "注册表", "regworkshop", "设备管理",
                       "控制面板", "control panel", "系统", "修复", "引导", "rufus", "wintool",
                       "程序和功能", "服务", "计算机管理", "命令提示符", "cmd", "powershell",
                       "声音", "关机", "重启", "注销", "用户账户", "运行", "任务管理器",
                       "组策略", "火绒", "安全", "杀毒")) return "系统";

            if (Hit(s, "office", "word", "excel", "powerpoint", "ppt", "wps", "pdf", "notion",
                       "印象笔记", "思维导图", "xmind", "有道", "翻译", "文档", "表格", "onenote",
                       "markitdown", "workbuddy")) return "办公";

            // CAD / EDA / 图像设计
            if (Hit(s, "photoshop", "photo", "corel", "cad", "altium", "protel", "proe", "pro/e",
                       "solidworks", "edrawmax", "绘图", "图形", "设计", "图像", "illustrator",
                       "figma", "eda", "三维", "3d")) return "设计";

            if (Hit(s, "优酷", "影视", "爱奇艺", "腾讯视频", "网易云", "音乐", "player", "vlc",
                       "漫剧", "动漫", "bilibili", "哔哩", "视频", "potplayer", "播放器",
                       "剪映", "jianying", "剪辑", "audition", "aimp", "kwmusic", "mp3",
                       "foobar", "音频", "audio")) return "影音";

            if (Hit(s, "clean", "清理", "管家", "geek", "卸载", "精灵", "升级", "图件", "wsapp",
                       "测试", "工具", "压缩", "解压", "截图", "计算器", "录屏", "二维码",
                       "autohotkey", "cheat engine", "beyond compare", "管理器", "burner",
                       "efftool", "fab", "copy lnk", "del lnk")) return "工具";

            return "其他";
        }
    }

    // ======================= 首字母（系统页的字母视图用它分组） =======================
    internal static class LetterIndex
    {
        // GBK 双字节码里各拼音首字母的起始码位，GB2312 汉字表的分区边界
        private static readonly int[] Bound = {
            0xB0A1, 0xB0C5, 0xB2C1, 0xB4EE, 0xB6EA, 0xB7A2, 0xB8C1, 0xB9FE,
            0xBBF7, 0xBFA6, 0xC0AC, 0xC2E8, 0xC4C3, 0xC5B6, 0xC5BE, 0xC6DA,
            0xC8BB, 0xC8F6, 0xCBFA, 0xCDDA, 0xCEF4, 0xD1B9, 0xD4D1
        };
        private static readonly char[] Letter = {
            'A','B','C','D','E','F','G','H','J','K','L','M','N','O','P','Q','R','S','T','W','X','Y','Z'
        };
        private const int Tail = 0xD7FA;

        private static Encoding _gbk;
        private static Encoding Gbk
        {
            get
            {
                if (_gbk == null)
                {
                    try { _gbk = Encoding.GetEncoding(936); }
                    catch { _gbk = Encoding.Default; }
                }
                return _gbk;
            }
        }

        public static char Of(string text)
        {
            if (string.IsNullOrEmpty(text)) return '#';
            string s = text.Trim();
            if (s.Length == 0) return '#';

            char c = s[0];
            if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')) return char.ToUpperInvariant(c);
            if (c < 0x4E00 || c > 0x9FFF) return '#';

            try
            {
                byte[] b = Gbk.GetBytes(s.Substring(0, 1));
                if (b.Length < 2) return '#';
                int code = (b[0] << 8) + b[1];
                if (code < Bound[0] || code > Tail) return '#';
                for (int i = Bound.Length - 1; i >= 0; i--)
                    if (code >= Bound[i]) return Letter[i];
            }
            catch { }
            return '#';
        }

        // A→Z 顺序，数字和其它排在最后
        public static int Rank(char c)
        {
            return c == '#' ? 999 : (int)c;
        }
    }

    // ======================= 应用图标 =======================
    internal static class AppIcon
    {
        public static Icon Create()
        {
            try
            {
                using (Bitmap bmp = new Bitmap(64, 64))
                {
                    using (Graphics g = Graphics.FromImage(bmp))
                    {
                        g.SmoothingMode = SmoothingMode.AntiAlias;
                        Rectangle r = new Rectangle(2, 2, 60, 60);
                        using (GraphicsPath p = DrawUtil.Round(r, 15))
                        using (LinearGradientBrush b = new LinearGradientBrush(r,
                            Color.FromArgb(86, 148, 255), Color.FromArgb(28, 92, 226), 50f))
                            g.FillPath(b, p);
                        using (SolidBrush w = new SolidBrush(Color.White))
                        {
                            g.FillRectangle(w, 17, 17, 13, 13);
                            g.FillRectangle(w, 35, 17, 13, 13);
                            g.FillRectangle(w, 17, 35, 13, 13);
                            g.FillRectangle(w, 35, 35, 13, 13);
                        }
                    }
                    IntPtr h = bmp.GetHicon();
                    return Icon.FromHandle(h);
                }
            }
            catch { return SystemIcons.Application; }
        }
    }

    // ======================= 图标按钮 =======================
    internal enum IconKind { Refresh, Folder, More, Search }

    internal class IconButton : Control
    {
        public IconKind Kind;
        private float _scale;
        private bool _hover;

        public IconButton(IconKind kind, float scale)
        {
            Kind = kind;
            _scale = scale;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            BackColor = Theme.Bg;
            Cursor = Cursors.Hand;
            Size = new Size((int)(34 * scale), (int)(34 * scale));
        }

        protected override void OnMouseEnter(EventArgs e) { _hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.Clear(Theme.Bg);

            if (_hover)
            {
                using (GraphicsPath p = DrawUtil.Round(new Rectangle(0, 0, Width - 1, Height - 1), (int)(8 * _scale)))
                using (SolidBrush b = new SolidBrush(Theme.HoverBg))
                    g.FillPath(b, p);
            }

            Color c = _hover ? Theme.Text : Theme.SubText;
            float cx = Width / 2f;
            float cy = Height / 2f;
            float u = 7.5f * _scale;

            if (Kind == IconKind.Refresh)
            {
                using (Pen pen = new Pen(c, 1.5f * _scale))
                {
                    pen.StartCap = LineCap.Round;
                    pen.EndCap = LineCap.Round;
                    g.DrawArc(pen, cx - u, cy - u, u * 2, u * 2, 40, 285);
                }
                double a = 40 * Math.PI / 180.0;
                float ex = cx + u * (float)Math.Cos(a);
                float ey = cy + u * (float)Math.Sin(a);
                using (SolidBrush b = new SolidBrush(c))
                {
                    PointF[] pts = new PointF[3];
                    pts[0] = new PointF(ex + 4.2f * _scale, ey - 1.2f * _scale);
                    pts[1] = new PointF(ex - 3.2f * _scale, ey - 1.6f * _scale);
                    pts[2] = new PointF(ex + 0.8f * _scale, ey + 4.0f * _scale);
                    g.FillPolygon(b, pts);
                }
            }
            else if (Kind == IconKind.Folder)
            {
                using (Pen pen = new Pen(c, 1.5f * _scale))
                {
                    pen.StartCap = LineCap.Round;
                    pen.EndCap = LineCap.Round;
                    pen.LineJoin = LineJoin.Round;
                    float x = cx - 7 * _scale, y = cy - 5.5f * _scale;
                    float w = 14 * _scale, h = 11 * _scale;
                    using (GraphicsPath fp = new GraphicsPath())
                    {
                        fp.AddLine(x, y + 2 * _scale, x + 4.5f * _scale, y + 2 * _scale);
                        fp.AddLine(x + 4.5f * _scale, y + 2 * _scale, x + 6.2f * _scale, y + 4 * _scale);
                        fp.AddLine(x + 6.2f * _scale, y + 4 * _scale, x + w, y + 4 * _scale);
                        fp.AddLine(x + w, y + 4 * _scale, x + w, y + h);
                        fp.AddLine(x + w, y + h, x, y + h);
                        fp.CloseFigure();
                        g.DrawPath(pen, fp);
                    }
                }
            }
            else if (Kind == IconKind.Search)
            {
                using (Pen pen = new Pen(c, 1.5f * _scale))
                {
                    pen.StartCap = LineCap.Round;
                    pen.EndCap = LineCap.Round;
                    float rr = 5.2f * _scale;
                    float ox = cx - 1f * _scale, oy = cy - 1f * _scale;
                    g.DrawEllipse(pen, ox - rr, oy - rr, rr * 2, rr * 2);
                    g.DrawLine(pen, ox + rr * 0.70f, oy + rr * 0.70f, ox + rr * 1.75f, oy + rr * 1.75f);
                }
            }
            else
            {
                using (SolidBrush b = new SolidBrush(c))
                {
                    for (int i = -1; i <= 1; i++)
                        g.FillEllipse(b, cx - 1.4f * _scale, cy + i * 4.6f * _scale - 1.4f * _scale,
                            2.8f * _scale, 2.8f * _scale);
                }
            }
        }
    }

    // ======================= 自定义标题栏（一体化窗口） =======================
    // ======================= 视图切换按钮（系统页用） =======================
    internal class ViewButton : Control
    {
        private float _scale;
        private bool _hover;
        private string _label = "视图：字母";

        public ViewButton(float scale)
        {
            _scale = scale;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            BackColor = Theme.Bg;
            Cursor = Cursors.Hand;
            Font = new Font("Microsoft YaHei UI", 8.5f);
            Height = (int)Math.Round(30 * scale);
            SetLabel("字母");
        }

        public void SetLabel(string view)
        {
            _label = "视图：" + view;
            Size sz = TextRenderer.MeasureText(_label + "   ", Font);
            Width = sz.Width + (int)Math.Round(20 * _scale);
            Invalidate();
        }

        protected override void OnMouseEnter(EventArgs e) { _hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.Clear(BackColor);

            Rectangle r = new Rectangle(0, 0, Width - 1, Height - 1);
            using (GraphicsPath p = DrawUtil.Round(r, (int)Math.Round(7 * _scale)))
            {
                using (SolidBrush b = new SolidBrush(_hover ? Theme.HoverBg : Theme.Bg)) g.FillPath(b, p);
                using (Pen pen = new Pen(Theme.Border)) g.DrawPath(pen, p);
            }

            Rectangle tr = new Rectangle((int)Math.Round(9 * _scale), 0,
                Width - (int)Math.Round(22 * _scale), Height);
            TextRenderer.DrawText(g, _label, Font, tr, Theme.SubText,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix |
                TextFormatFlags.EndEllipsis);

            int cx = Width - (int)Math.Round(11 * _scale);
            int cy = Height / 2;
            int s = Math.Max(3, (int)Math.Round(3.5 * _scale));
            using (SolidBrush b = new SolidBrush(Theme.SubText))
                g.FillPolygon(b, new Point[] {
                    new Point(cx - s, cy - s / 2), new Point(cx + s, cy - s / 2), new Point(cx, cy + s) });
        }
    }

    internal class TitleBar : Control
    {
        [DllImport("user32.dll")]
        private static extern bool ReleaseCapture();
        [DllImport("user32.dll", CharSet = CharSet.Auto)]
        private static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, IntPtr lParam);

        private bool _dragging;
        private Point _dragStartScreen;
        private Point _dragStartForm;
        // 右上角三个窗口按钮（最小化 / 最大化 / 关闭）
        private bool _showChrome = true;

        private float _scale;
        private Bitmap _icon;
        private int _hover = -1;
        private int _pressed = -1;
        private int _btnW;

        // 右上角最小化按钮左边的更新提示（有没有新版本）
        private string _badge = "";
        private bool _badgeHot;
        private bool _badgeHover;
        private bool _badgePressed;
        public event EventHandler BadgeClick;

        public string BadgeText
        {
            get { return _badge; }
            set
            {
                string v = (value ?? "").Trim();
                if (_badge == v) return;
                _badge = v;
                _badgeHover = false;
                _badgePressed = false;
                Invalidate();
            }
        }

        public bool BadgeHot
        {
            get { return _badgeHot; }
            set { if (_badgeHot != value) { _badgeHot = value; Invalidate(); } }
        }

        private Rectangle BadgeRect()
        {
            if (_badge.Length == 0) return Rectangle.Empty;
            int h = S(22);
            Size sz = TextRenderer.MeasureText(_badge, Font);
            int w = sz.Width + S(16);
            int right = Width - (_showChrome ? _btnW * 3 : 0) - S(8);
            int left = right - w;
            if (left < S(4)) return Rectangle.Empty;
            return new Rectangle(left, (Height - h) / 2, w, h);
        }

        private bool HitBadge(Point p)
        {
            Rectangle r = BadgeRect();
            return !r.IsEmpty && r.Contains(p);
        }

        // 两个页面标签：0 = 我的（自定义面板），1 = 系统（开始菜单里的应用）
        private static readonly string[] PageTabs = { "我的", "系统" };
        private static readonly int[] OrderMyFirst = { 0, 1 };
        private static readonly int[] OrderSysFirst = { 1, 0 };
        private bool _sysFirst;
        private int _page;
        private int _tabHover = -1;
        private int _tabPressed = -1;

        public event EventHandler MinClick;
        public event EventHandler MaxClick;
        public event EventHandler CloseClick;
        public event EventHandler PageChanged;
        public bool IsMaximized;

        // 系统页排到最前面时，标签顺序反过来，点击映射也跟着变
        public bool SysFirst
        {
            get { return _sysFirst; }
            set { if (_sysFirst != value) { _sysFirst = value; Invalidate(); } }
        }

        private int[] OrderTabs { get { return _sysFirst ? OrderSysFirst : OrderMyFirst; } }

        public int Page
        {
            get { return _page; }
            set { if (_page != value) { _page = value; Invalidate(); } }
        }

        public TitleBar(float scale, Bitmap icon)
        {
            _scale = scale;
            _icon = icon;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            BackColor = Theme.Bg;
            _btnW = (int)(46 * scale);
            Height = (int)(38 * scale);
        }

        private int S(int v) { return (int)Math.Round(v * _scale); }

        // 标签从图标右侧开始排
        private int TabLeft { get { return S(14) + S(16) + S(10); } }
        private int TabWidth { get { return S(54); } }
        private int TabGap { get { return S(6); } }
        private int TabHeight { get { return S(24); } }

        private int HitTab(int x, int y)
        {
            if (y < (Height - TabHeight) / 2 - S(3) || y > (Height + TabHeight) / 2 + S(3)) return -1;
            int left = TabLeft;
            int[] ord = OrderTabs;
            for (int i = 0; i < ord.Length; i++)
            {
                int l = left + i * (TabWidth + TabGap);
                if (x >= l && x < l + TabWidth) return ord[i];
            }
            return -1;
        }

        private int HitButton(int x)
        {
            if (!_showChrome) return -1;
            int baseX = Width - _btnW * 3;
            if (x < baseX || x >= Width) return -1;
            int i = (x - baseX) / _btnW;
            if (i < 0) i = 0;
            if (i > 2) i = 2;
            return i;
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            int b = HitButton(e.X);
            if (b != _hover) { _hover = b; Invalidate(); }

            bool bh = _badgeHot && HitBadge(e.Location);
            if (bh != _badgeHover)
            {
                _badgeHover = bh;
                Cursor = bh ? Cursors.Hand : Cursors.Default;
                Invalidate();
            }

            int tab = _dragging ? -1 : HitTab(e.X, e.Y);
            if (tab != _tabHover) { _tabHover = tab; Invalidate(); }

            if (_dragging)
            {
                Form f = FindForm();
                if (f != null)
                {
                    if (f.WindowState == FormWindowState.Maximized)
                    {
                        // 最大化时拖动：先还原，再继续跟着鼠标
                        f.WindowState = FormWindowState.Normal;
                        _dragStartForm = f.Location;
                        _dragStartScreen = Cursor.Position;
                    }
                    Point d = new Point(Cursor.Position.X - _dragStartScreen.X,
                                        Cursor.Position.Y - _dragStartScreen.Y);
                    int nx = _dragStartForm.X + d.X;
                    int ny = _dragStartForm.Y + d.Y;

                    // 不让窗口被拖出屏幕（以鼠标所在显示器的工作区为准）
                    Rectangle wa = Screen.FromPoint(Cursor.Position).WorkingArea;
                    int maxX = wa.Right - f.Width;
                    int maxY = wa.Bottom - f.Height;
                    if (maxX < wa.Left) maxX = wa.Left;
                    if (maxY < wa.Top) maxY = wa.Top;
                    if (nx < wa.Left) nx = wa.Left;
                    if (nx > maxX) nx = maxX;
                    if (ny < wa.Top) ny = wa.Top;
                    if (ny > maxY) ny = maxY;

                    f.Location = new Point(nx, ny);
                }
            }
            base.OnMouseMove(e);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            if (_hover != -1) { _hover = -1; Invalidate(); }
            if (_tabHover != -1) { _tabHover = -1; Invalidate(); }
            if (_badgeHover) { _badgeHover = false; Cursor = Cursors.Default; Invalidate(); }
            base.OnMouseLeave(e);
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) { base.OnMouseDown(e); return; }

            int b = HitButton(e.X);
            if (b >= 0) { _pressed = b; Invalidate(); return; }

            // 更新提示：按下不拖动窗口，松手才触发
            if (_badgeHot && HitBadge(e.Location)) { _badgePressed = true; Invalidate(); return; }

            // 标签按下去只点亮，松手时才真的切页面（跟普通按钮一致）
            int tab = HitTab(e.X, e.Y);
            if (tab >= 0) { _tabPressed = tab; Invalidate(); return; }

            // 空白处按下：自己拖动窗口
            Form f = FindForm();
            if (f != null)
            {
                _dragging = true;
                _dragStartScreen = Cursor.Position;
                _dragStartForm = f.Location;
                Capture = true;
            }
            base.OnMouseDown(e);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) { base.OnMouseUp(e); return; }

            _dragging = false;
            Capture = false;

            int b = HitButton(e.X);
            int p = _pressed;
            _pressed = -1;

            bool bp = _badgePressed;
            _badgePressed = false;
            bool badgeHit = _badgeHot && HitBadge(e.Location);

            int tab = HitTab(e.X, e.Y);
            int tp = _tabPressed;
            _tabPressed = -1;
            Invalidate();

            if (bp && badgeHit && BadgeClick != null)
            {
                BadgeClick(this, EventArgs.Empty);
                base.OnMouseUp(e);
                return;
            }

            if (tp >= 0 && tp == tab && PageChanged != null)
            {
                Page = tp;
                PageChanged(this, EventArgs.Empty);
            }

            if (p >= 0 && p == b)
            {
                if (p == 0 && MinClick != null) MinClick(this, EventArgs.Empty);
                else if (p == 1 && MaxClick != null) MaxClick(this, EventArgs.Empty);
                else if (p == 2 && CloseClick != null) CloseClick(this, EventArgs.Empty);
            }
            base.OnMouseUp(e);
        }

        protected override void OnDoubleClick(EventArgs e)
        {
            Point pt = PointToClient(Cursor.Position);
            if (HitButton(pt.X) < 0 && !HitBadge(pt) && MaxClick != null) MaxClick(this, EventArgs.Empty);
            base.OnDoubleClick(e);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;
            g.Clear(Theme.Bg);

            // 左侧图标 + 页面切换标签
            int iconPx = S(16);
            int x = S(14);
            if (_icon != null)
            {
                Rectangle ir = new Rectangle(x, (Height - iconPx) / 2, iconPx, iconPx);
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                g.DrawImage(_icon, ir);
            }

            int tabTop = (Height - TabHeight) / 2;
            int[] order = OrderTabs;
            for (int i = 0; i < order.Length; i++)
            {
                int pid = order[i];
                int l = TabLeft + i * (TabWidth + TabGap);
                Rectangle r = new Rectangle(l, tabTop, TabWidth, TabHeight);
                bool on = (pid == _page);
                bool hov = (pid == _tabHover);

                using (GraphicsPath path = DrawUtil.Round(r, TabHeight / 2))
                {
                    if (on)
                    {
                        using (SolidBrush b = new SolidBrush(Theme.AccentSoft)) g.FillPath(b, path);
                        using (Pen pen = new Pen(Theme.Accent, 1f)) g.DrawPath(pen, path);
                    }
                    else if (hov || pid == _tabPressed)
                    {
                        using (SolidBrush b = new SolidBrush(Theme.HoverBg)) g.FillPath(b, path);
                    }
                }

                TextRenderer.DrawText(g, PageTabs[pid], Font, r, on ? Theme.Accent : Theme.SubText,
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix);
            }

            // 右侧不再画最小化/最大化/关闭三个按钮：窗口常驻托盘 + 贴边收起，用不上它们
            if (_showChrome)
            {
                for (int i = 0; i < 3; i++)
                {
                    int bx = Width - _btnW * 3 + i * _btnW;
                    bool hov = (_hover == i);
                    bool prs = (_pressed == i);

                    Color bg = Color.Empty;
                    if (i == 2 && (hov || prs)) bg = Color.FromArgb(232, 17, 35);
                    else if (hov || prs) bg = Theme.HoverBg;

                    if (bg != Color.Empty)
                    {
                        using (SolidBrush b = new SolidBrush(bg))
                            g.FillRectangle(b, bx, 0, _btnW, Height);
                    }

                    Color fg = (i == 2 && (hov || prs)) ? Color.White : Theme.Text;
                    DrawGlyph(g, i, bx, fg);
                }
            }

            // 最小化按钮左边：更新提示（有新版本时可点）
            Rectangle br = BadgeRect();
            if (!br.IsEmpty)
            {
                using (GraphicsPath path = DrawUtil.Round(br, br.Height / 2))
                {
                    if (_badgeHot)
                    {
                        Color fill = (_badgeHover || _badgePressed) ? Theme.Accent : Theme.AccentSoft;
                        using (SolidBrush b = new SolidBrush(fill)) g.FillPath(b, path);
                        using (Pen pen = new Pen(Theme.Accent, 1f)) g.DrawPath(pen, path);
                    }
                    else if (_badgeHover)
                    {
                        using (SolidBrush b = new SolidBrush(Theme.HoverBg)) g.FillPath(b, path);
                    }
                }

                Color fg2 = _badgeHot ? ((_badgeHover || _badgePressed) ? Color.White : Theme.Accent) : Theme.SubText;
                TextRenderer.DrawText(g, _badge, Font, br, fg2,
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix);
            }

            // 底部分隔线，和下面的头部连成一体
            using (Pen p = new Pen(Theme.Line))
                g.DrawLine(p, 0, Height - 1, Width, Height - 1);
        }

        private void DrawGlyph(Graphics g, int kind, int bx, Color color)
        {
            int cx = bx + _btnW / 2;
            int cy = Height / 2;
            int d = S(10);

            using (Pen p = new Pen(color, 1f))
            {
                if (kind == 0)
                {
                    g.DrawLine(p, cx - d / 2, cy, cx + d / 2, cy);
                }
                else if (kind == 1)
                {
                    if (!IsMaximized)
                    {
                        g.DrawRectangle(p, cx - d / 2, cy - d / 2, d, d);
                    }
                    else
                    {
                        int o = S(2);
                        g.DrawRectangle(p, cx - d / 2, cy - d / 2 + o, d - o, d - o);
                        g.DrawLine(p, cx - d / 2, cy - d / 2, cx + d / 2 - o, cy - d / 2);
                        g.DrawLine(p, cx + d / 2 - o, cy - d / 2, cx + d / 2 - o, cy + d / 2);
                    }
                }
                else
                {
                    g.DrawLine(p, cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
                    g.DrawLine(p, cx + d / 2, cy - d / 2, cx - d / 2, cy + d / 2);
                }
            }
        }
    }

    // ======================= 搜索框 =======================
    // 搜索框右侧的清除按钮
    internal class ClearGlyph : Control
    {
        private float _scale;
        private bool _hover;

        public ClearGlyph(float scale)
        {
            _scale = scale;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            Size = new Size((int)(22 * scale), (int)(22 * scale));
            Cursor = Cursors.Hand;
        }

        protected override void OnMouseEnter(EventArgs e) { _hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.Clear(Theme.Card);

            if (_hover)
            {
                int d = (int)(17 * _scale);
                Rectangle rr = new Rectangle((Width - d) / 2, (Height - d) / 2, d, d);
                using (SolidBrush b = new SolidBrush(Theme.HoverBg))
                    g.FillEllipse(b, rr);
            }

            int m = (int)(6.5f * _scale);
            using (Pen p = new Pen(_hover ? Theme.Text : Theme.SubText, 1.4f * _scale))
            {
                p.StartCap = LineCap.Round;
                p.EndCap = LineCap.Round;
                g.DrawLine(p, m, m, Width - m, Height - m);
                g.DrawLine(p, Width - m, m, m, Height - m);
            }
        }
    }

    internal class SearchBox : Panel
    {
        public TextBox Box;
        private float _scale;
        private ClearGlyph _clear;

        public event EventHandler ClearClicked;

        public SearchBox(float scale)
        {
            _scale = scale;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            BackColor = Theme.Bg;

            Box = new TextBox();
            Box.BorderStyle = BorderStyle.None;
            Box.BackColor = Theme.Card;
            Box.ForeColor = Theme.Text;
            Box.Font = new Font("Microsoft YaHei UI", 9.5f);
            Controls.Add(Box);

            _clear = new ClearGlyph(scale);
            _clear.Visible = false;
            _clear.Click += delegate { if (ClearClicked != null) ClearClicked(this, EventArgs.Empty); };
            Controls.Add(_clear);
            _clear.BringToFront();

            Resize += OnResized;
        }

        private void OnResized(object sender, EventArgs e)
        {
            int left = (int)(34 * _scale);
            int right = _clear != null && _clear.Visible ? (int)(30 * _scale) : (int)(12 * _scale);
            int h = Box.PreferredHeight;
            int w = Width - left - right;
            if (w < 10) w = 10;
            Box.SetBounds(left, (Height - h) / 2, w, h);

            if (_clear != null)
                _clear.SetBounds(Width - (int)(8 * _scale) - _clear.Width,
                    (Height - _clear.Height) / 2, _clear.Width, _clear.Height);
        }

        public void SetClearVisible(bool v)
        {
            if (_clear == null || _clear.Visible == v) return;
            _clear.Visible = v;
            OnResized(null, EventArgs.Empty);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.Clear(Theme.Bg);

            Rectangle r = new Rectangle(0, 0, Width - 1, Height - 1);
            using (GraphicsPath p = DrawUtil.Round(r, (int)(8 * _scale)))
            {
                using (SolidBrush b = new SolidBrush(Theme.Card)) g.FillPath(b, p);
                using (Pen pen = new Pen(Theme.Border, 1f)) g.DrawPath(pen, p);
            }

            float cx = 18 * _scale;
            float cy = Height / 2f;
            float rr = 5.2f * _scale;
            using (Pen pen = new Pen(Theme.SubText, 1.5f * _scale))
            {
                pen.StartCap = LineCap.Round;
                pen.EndCap = LineCap.Round;
                g.DrawEllipse(pen, cx - rr, cy - rr, rr * 2, rr * 2);
                g.DrawLine(pen, cx + rr * 0.70f, cy + rr * 0.70f, cx + rr * 1.65f, cy + rr * 1.65f);
            }
        }
    }

    // ======================= 分类标题 =======================
    internal class GroupHeader : Control
    {
        public string GroupName = "";
        public int Count;
        public bool Collapsed;
        // 字母视图用：只画一个灰色字母，没有箭头、数字和分隔线，跟开始菜单的索引一样
        public bool Simple;
        private bool _hover;
        private readonly float _scale;

        public event EventHandler Toggle;

        public GroupHeader(string name, int count, bool collapsed, float scale, bool simple)
        {
            GroupName = name;
            Count = count;
            Collapsed = collapsed;
            Simple = simple;
            _scale = scale;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            BackColor = Theme.Bg;
            Height = (int)((simple ? 28 : 34) * scale);
            Cursor = Cursors.Hand;
        }

        protected override void OnMouseEnter(EventArgs e) { _hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (e.Button == MouseButtons.Left && Toggle != null) Toggle(this, EventArgs.Empty);
            base.OnMouseDown(e);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;
            g.Clear(BackColor);

            if (Simple)
            {
                // 纯文字字母：小号、灰色、无装饰
                using (Font f = new Font("Microsoft YaHei UI", 9f))
                using (SolidBrush b = new SolidBrush(_hover ? Theme.Text : Theme.SubText))
                    g.DrawString(GroupName, f, b, (int)(24 * _scale),
                        (Height - g.MeasureString(GroupName, f).Height) / 2f);
                return;
            }

            int pad = (int)(2 * _scale);
            int cx = pad + (int)(9 * _scale);
            int cy = Height / 2;
            float r = 3.6f * _scale;

            PointF[] tri;
            if (Collapsed)
                tri = new PointF[] {
                    new PointF(cx - r * 0.55f, cy - r),
                    new PointF(cx + r * 0.95f, cy),
                    new PointF(cx - r * 0.55f, cy + r) };
            else
                tri = new PointF[] {
                    new PointF(cx - r, cy - r * 0.55f),
                    new PointF(cx + r, cy - r * 0.55f),
                    new PointF(cx, cy + r * 0.95f) };

            using (SolidBrush b = new SolidBrush(_hover ? Theme.Text : Theme.SubText))
                g.FillPolygon(b, tri);

            float tx = cx + (int)(11 * _scale);
            using (Font fName = new Font("Microsoft YaHei UI", 9f, FontStyle.Bold))
            {
                SizeF sz = g.MeasureString(GroupName, fName);
                using (SolidBrush b = new SolidBrush(Theme.Text))
                    g.DrawString(GroupName, fName, b, tx, (Height - sz.Height) / 2f);

                using (Font fNum = new Font("Microsoft YaHei UI", 8f))
                using (SolidBrush b2 = new SolidBrush(Theme.SubText))
                    g.DrawString(Count.ToString(), fNum, b2, tx + sz.Width + 2, (Height - sz.Height) / 2f + 2);
            }

            using (Pen p = new Pen(Theme.Line))
                g.DrawLine(p, pad, Height - 1, Width - pad, Height - 1);
        }
    }

    // ======================= 图标磁贴 =======================
    internal class IconTile : Control
    {
        public AppEntry Entry;
        public event EventHandler Launch;
        public event EventHandler ContextRequested;
        /// 点击时把「谁被点了、按了什么键」交给宿主决定选中范围
        public event MouseEventHandler SelectionRequested;

        private Bitmap _icon;
        private int _iconPx;
        private bool _hover;
        private bool _selected;
        public bool Dragging;

        // 列表视图：一行一个，小图标 + 单行名称
        public bool ListMode;
        // 紧凑网格（字母视图）：固定的小图标位置和更紧的排版
        private bool _compact;
        private float _scale = 1f;
        private int _listIconPx;

        // true = 单击打开，false = 双击打开（全局开关）
        public static bool SingleClickOpen = true;

        public void RaiseLaunch()
        {
            if (Launch != null) Launch(this, EventArgs.Empty);
        }

        public IconTile(AppEntry entry, Bitmap icon, int iconPx, float scale)
        {
            Entry = entry;
            _icon = icon;
            _iconPx = iconPx;
            _scale = scale;

            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw |
                     ControlStyles.StandardClick | ControlStyles.StandardDoubleClick, true);
            BackColor = Theme.Bg;
            Size = new Size((int)(100 * scale), (int)(98 * scale));
            Margin = new Padding((int)(1 * scale));
            Cursor = Cursors.Hand;
            Font = new Font("Microsoft YaHei UI", 8.5f);

            DoubleClick += delegate
            {
                if (!SingleClickOpen && Launch != null) Launch(this, EventArgs.Empty);
            };
        }

        public bool Selected
        {
            get { return _selected; }
            set { if (_selected != value) { _selected = value; Invalidate(); } }
        }

        public Bitmap IconImage { get { return _icon; } }
        public int IconPx { get { return _iconPx; } }

        // 切到列表模式：撑满一行，图标缩小
        public void UseListMode(int width, int px)
        {
            ListMode = true;
            _listIconPx = px;
            Size = new Size(width, (int)Math.Round(42 * _scale));
            Margin = new Padding(0, (int)Math.Round(1 * _scale), 0, 0);
        }

        // 紧凑网格（字母视图）：小图标、小字、窄磁贴，跟开始菜单的密排一样
        public void UseCompactMode(int w, int h)
        {
            _compact = true;
            Size = new Size(w, h);
            Margin = new Padding((int)Math.Round(1 * _scale), 0, (int)Math.Round(1 * _scale), (int)Math.Round(6 * _scale));
            Font = new Font("Microsoft YaHei UI", 8f);
        }

        public void SetIcon(Bitmap bmp)
        {
            _icon = bmp;
            Invalidate();
        }

        protected override void OnMouseEnter(EventArgs e) { _hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            // 选中逻辑交给宿主：它需要区分「点一下」「Ctrl 点」「Shift 点」「右键点」
            if (SelectionRequested != null)
            {
                SelectionRequested(this, e);
            }
            else if (Parent != null)
            {
                foreach (Control c in Parent.Controls)
                {
                    IconTile t = c as IconTile;
                    if (t != null) t.Selected = (t == this);
                }
            }
            base.OnMouseDown(e);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            if (e.Button == MouseButtons.Right && ContextRequested != null)
                ContextRequested(this, EventArgs.Empty);
            base.OnMouseUp(e);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            g.Clear(BackColor);

            Rectangle r = new Rectangle(0, 0, Width - 1, Height - 1);
            if (_hover || _selected || Dragging)
            {
                using (GraphicsPath p = DrawUtil.Round(r, ListMode ? (int)(7 * _scale) : (int)(10 * (Width / 100.0))))
                {
                    using (SolidBrush b = new SolidBrush((_selected || Dragging) ? Theme.AccentSoft : Theme.Card))
                        g.FillPath(b, p);

                    if (Dragging)
                    {
                        using (Pen pen = new Pen(Theme.Accent, 1.6f))
                        {
                            pen.DashStyle = DashStyle.Dash;
                            pen.DashPattern = new float[] { 3f, 3f };
                            g.DrawPath(pen, p);
                        }
                    }
                    else
                    {
                        using (Pen pen = new Pen(_selected ? Theme.Accent : Theme.Border, _selected ? 1.8f : 1f))
                            g.DrawPath(pen, p);
                    }
                }
            }

            if (_icon != null)
            {
                if (ListMode)
                {
                    // 列表：图标靠左，垂直居中，名称单行
                    int side = _listIconPx > 0 ? _listIconPx : _iconPx;
                    Rectangle lir = new Rectangle((int)(10 * _scale), (Height - side) / 2, side, side);
                    if (Dragging)
                    {
                        using (ImageAttributes ia = new ImageAttributes())
                        {
                            ColorMatrix cm = new ColorMatrix();
                            cm.Matrix33 = 0.22f;
                            ia.SetColorMatrix(cm, ColorMatrixFlag.Default, ColorAdjustType.Bitmap);
                            g.DrawImage(_icon, lir, 0, 0, _icon.Width, _icon.Height, GraphicsUnit.Pixel, ia);
                        }
                    }
                    else g.DrawImage(_icon, lir);

                    int lx = lir.Right + (int)(12 * _scale);
                    Rectangle lr = new Rectangle(lx, 0, Math.Max(20, Width - lx - (int)(12 * _scale)), Height);
                    Color lc = Dragging ? Color.FromArgb(178, 183, 192) : (Entry.Broken ? Theme.SubText : Theme.Text);
                    TextRenderer.DrawText(g, Entry.DisplayName, Font, lr, lc,
                        TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis |
                        TextFormatFlags.NoPrefix);
                    return;
                }

                int ix = (Width - _iconPx) / 2;
                int iy = _compact ? (int)Math.Round(6 * _scale) : (int)(8 * (Width / 100.0));
                Rectangle ir = new Rectangle(ix, iy, _iconPx, _iconPx);

                if (Dragging)
                {
                    // 原位图标淡出，避免和拖影重叠
                    using (ImageAttributes ia = new ImageAttributes())
                    {
                        ColorMatrix cm = new ColorMatrix();
                        cm.Matrix33 = 0.22f;
                        ia.SetColorMatrix(cm, ColorMatrixFlag.Default, ColorAdjustType.Bitmap);
                        g.DrawImage(_icon, ir, 0, 0, _icon.Width, _icon.Height, GraphicsUnit.Pixel, ia);
                    }
                }
                else
                {
                    g.DrawImage(_icon, ir);
                }
            }

            int top = _compact
                ? (int)Math.Round(6 * _scale) + _iconPx + (int)Math.Round(7 * _scale)
                : (int)(8 * (Width / 100.0)) + _iconPx + (int)(5 * (Width / 100.0));
            int padX = _compact ? (int)Math.Round(1 * _scale) : (int)(5 * (Width / 100.0));
            Rectangle tr = new Rectangle(padX, top, Width - padX * 2, Height - top - (int)(2 * (Width / 100.0)));
            if (_compact)
            {
                // 开始菜单那样最多两行，多的用省略号收掉，不咬到下一行
                int twoLines = (int)Math.Round(30 * _scale);
                tr.Height = Math.Min(tr.Height, twoLines);
            }
            if (tr.Height < 10) tr.Height = 10;

            Color tc = Dragging ? Color.FromArgb(178, 183, 192) : (Entry.Broken ? Theme.SubText : Theme.Text);
            TextRenderer.DrawText(g, Entry.DisplayName, Font, tr, tc,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.Top | TextFormatFlags.WordBreak |
                TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }
    }

    // ======================= 深色菜单配色 =======================
    internal class DarkColorTable : ProfessionalColorTable
    {
        public override Color ToolStripDropDownBackground { get { return Theme.Card; } }
        public override Color ImageMarginGradientBegin { get { return Theme.Card; } }
        public override Color ImageMarginGradientMiddle { get { return Theme.Card; } }
        public override Color ImageMarginGradientEnd { get { return Theme.Card; } }
        public override Color MenuBorder { get { return Theme.Border; } }
        public override Color MenuItemBorder { get { return Theme.AccentSoft; } }
        public override Color MenuItemSelected { get { return Theme.HoverBg; } }
        public override Color MenuItemSelectedGradientBegin { get { return Theme.HoverBg; } }
        public override Color MenuItemSelectedGradientEnd { get { return Theme.HoverBg; } }
        public override Color SeparatorDark { get { return Theme.Border; } }
        public override Color SeparatorLight { get { return Theme.Border; } }
    }

    /// 统一的菜单渲染器：文字、箭头、勾选标记全部用当前主题的颜色，
    /// 这样主菜单和子菜单（DropDown）不会一个白字一个黑字。
    internal class ThemeRenderer : ToolStripProfessionalRenderer
    {
        public ThemeRenderer() : base(new DarkColorTable())
        {
            RoundedEdges = false;
        }

        protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e)
        {
            e.TextColor = e.Item.Enabled ? Theme.Text : Theme.SubText;
            base.OnRenderItemText(e);
        }

        protected override void OnRenderArrow(ToolStripArrowRenderEventArgs e)
        {
            e.ArrowColor = Theme.SubText;
            base.OnRenderArrow(e);
        }

        protected override void OnRenderItemCheck(ToolStripItemImageRenderEventArgs e)
        {
            base.OnRenderItemCheck(e);
        }
    }

    // ======================= 悬浮滚动条 =======================
    internal class ScrollThumb : Control
    {
        private float _scale;
        private bool _hover;
        private bool _dragging;
        private int _grabDy;

        public int Value;
        public int Max = 1;
        public int ViewH = 1;
        public int ContentH = 1;

        public event EventHandler ValueChanged;
        public event EventHandler<MouseEventArgs> Wheeled;

        public ScrollThumb(float scale)
        {
            _scale = scale;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.SupportsTransparentBackColor, true);
            BackColor = Color.Transparent;
            Width = (int)(14 * scale);
            Cursor = Cursors.Default;
        }

        private int S(int v) { return (int)Math.Round(v * _scale); }

        public bool Needed { get { return ContentH > ViewH + 1; } }

        private void Metrics(out int thumbH, out int thumbY)
        {
            int trackH = Height;
            if (trackH < 8) trackH = 8;
            thumbH = (int)((double)ViewH / Math.Max(1, ContentH) * trackH);
            int minH = S(30);
            if (thumbH < minH) thumbH = minH;
            if (thumbH > trackH) thumbH = trackH;

            int span = trackH - thumbH;
            int maxScroll = Math.Max(1, ContentH - ViewH);
            thumbY = (int)((double)Value / maxScroll * span);
            if (thumbY < 0) thumbY = 0;
            if (thumbY > span) thumbY = span;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            if (!Needed) return;

            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;

            int thumbH, thumbY;
            Metrics(out thumbH, out thumbY);

            bool active = _hover || _dragging;
            int w = active ? S(9) : S(5);
            int x = Width - w - S(3);

            Color c;
            if (Theme.Dark)
                c = active ? Color.FromArgb(205, 168, 174, 184) : Color.FromArgb(110, 150, 156, 166);
            else
                c = active ? Color.FromArgb(150, 118, 126, 138) : Color.FromArgb(80, 140, 146, 156);

            using (SolidBrush b = new SolidBrush(c))
            using (GraphicsPath p = DrawUtil.Round(new Rectangle(x, thumbY, w, thumbH), w / 2))
                g.FillPath(b, p);
        }

        protected override void OnMouseEnter(EventArgs e) { _hover = true; Invalidate(); base.OnMouseEnter(e); }

        protected override void OnMouseLeave(EventArgs e)
        {
            _hover = false;
            if (!_dragging) Invalidate();
            base.OnMouseLeave(e);
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (!Needed) return;
            int thumbH, thumbY;
            Metrics(out thumbH, out thumbY);

            if (e.Y >= thumbY && e.Y <= thumbY + thumbH)
            {
                _dragging = true;
                _grabDy = e.Y - thumbY;
            }
            else
            {
                // 点空白处直接跳到该位置
                _dragging = true;
                _grabDy = thumbH / 2;
            }
            DragTo(e.Y);
            base.OnMouseDown(e);
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            if (_dragging) DragTo(e.Y);
            base.OnMouseMove(e);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            _dragging = false;
            Invalidate();
            base.OnMouseUp(e);
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            if (Wheeled != null) Wheeled(this, e);
            base.OnMouseWheel(e);
        }

        private void DragTo(int y)
        {
            int thumbH, thumbY;
            Metrics(out thumbH, out thumbY);
            int trackH = Height < 8 ? 8 : Height;
            int span = trackH - thumbH;
            if (span <= 0) return;

            int np = y - _grabDy;
            if (np < 0) np = 0;
            if (np > span) np = span;

            int maxScroll = Math.Max(1, ContentH - ViewH);
            int v = (int)Math.Round((double)np / span * maxScroll);
            if (v == Value) return;
            Value = v;
            Invalidate();
            if (ValueChanged != null) ValueChanged(this, EventArgs.Empty);
        }
    }

    // ======================= 输入对话框 =======================
    // ======================= 联网更新 =======================
    // 版本号从 GitHub 的 releases/latest 里取 tag_name（例如 v1.1.0），
    // 包里必须有一个 .exe 附件，程序会下载它、替换自己、然后重启。
    internal static class Updater
    {
        // 发版时改这里，并让 GitHub 上的 tag 与它一致（tag 可以带 v 前缀）
        public const string CurrentVersion = "1.0.9";

        // 默认更新仓库，可在 panel.cfg 的 updaterepo= 里改掉，不用重新编译
        public const string DefaultRepo = "ls888a/Launcher";

        internal class UpdateInfo
        {
            public bool Ok;
            public string Error = "";
            public string Version = "";
            public string Title = "";
            public string Notes = "";
            public string Url = "";
        }

        static Updater()
        {
            // GitHub 只接受 TLS 1.2 以上，而 .NET Framework 4.0 默认还是 SSL3 / TLS1.0
            try { ServicePointManager.SecurityProtocol = (SecurityProtocolType)3072 | (SecurityProtocolType)768; }
            catch { }
            ServicePointManager.DefaultConnectionLimit = 4;
        }

        public static string Normalize(string v)
        {
            if (v == null) return "";
            v = v.Trim();
            if (v.Length > 0 && (v[0] == 'v' || v[0] == 'V')) v = v.Substring(1);
            StringBuilder sb = new StringBuilder();
            foreach (char c in v)
            {
                if ((c >= '0' && c <= '9') || c == '.') sb.Append(c);
                else break;
            }
            return sb.ToString().TrimEnd('.');
        }

        public static int CompareVersion(string a, string b)
        {
            string[] x = Normalize(a).Split('.');
            string[] y = Normalize(b).Split('.');
            int n = Math.Max(x.Length, y.Length);
            for (int i = 0; i < n; i++)
            {
                int xi = 0, yi = 0;
                if (i < x.Length) int.TryParse(x[i], out xi);
                if (i < y.Length) int.TryParse(y[i], out yi);
                if (xi != yi) return xi < yi ? -1 : 1;
            }
            return 0;
        }

        private static string Pick(string json, string key)
        {
            Match m = Regex.Match(json, "\"" + key + "\"\\s*:\\s*\"((?:\\\\.|[^\"\\\\])*)\"");
            if (!m.Success) return "";
            string s = m.Groups[1].Value;
            s = s.Replace("\\r\\n", "\n").Replace("\\n", "\n").Replace("\\r", "").Replace("\\t", "  ");
            s = s.Replace("\\\"", "\"").Replace("\\\\", "\\").Replace("\\/", "/");
            return s;
        }

        // 同步请求，调用方负责放到后台线程
        public static UpdateInfo Check(string repo, string source, string apiOverride)
        {
            UpdateInfo info = new UpdateInfo();
            if (repo == null || repo.Trim().Length == 0)
            {
                info.Error = "还没有配置更新仓库。";
                return info;
            }
            repo = repo.Trim().Trim('/');
            bool gitee = string.Equals((source ?? "github").Trim(), "gitee", StringComparison.OrdinalIgnoreCase);
            string api;
            if (apiOverride != null && apiOverride.Trim().Length > 0)
                api = apiOverride.Trim().Replace("{repo}", repo);
            else
                api = gitee
                    ? "https://gitee.com/api/v5/repos/" + repo + "/releases/latest"
                    : "https://api.github.com/repos/" + repo + "/releases/latest";
            string siteName = gitee ? "Gitee" : "GitHub";
            try
            {
                HttpWebRequest req = (HttpWebRequest)WebRequest.Create(api);
                req.UserAgent = "Launcher-Updater/" + CurrentVersion;
                req.Accept = "application/vnd.github+json";
                req.Timeout = 12000;
                req.ReadWriteTimeout = 12000;
                req.AutomaticDecompression = DecompressionMethods.GZip;

                using (HttpWebResponse resp = (HttpWebResponse)req.GetResponse())
                using (Stream s = resp.GetResponseStream())
                using (StreamReader sr = new StreamReader(s, Encoding.UTF8))
                {
                    string json = sr.ReadToEnd();
                    info.Version = Normalize(Pick(json, "tag_name"));
                    info.Title = Pick(json, "name");
                    info.Notes = Pick(json, "body");

                    Match m = Regex.Match(json, "\"browser_download_url\"\\s*:\\s*\"([^\"]+?\\.exe)\"");
                    if (m.Success) info.Url = m.Groups[1].Value.Replace("\\/", "/");

                    if (info.Version.Length == 0)
                    {
                        info.Error = "最新发布里读不到版本号（tag 名不能为空，建议写成 v1.1.0 这种格式）。";
                        return info;
                    }
                    if (info.Url.Length == 0)
                    {
                        info.Error = "v" + info.Version + " 这个发布没有附带 .exe 文件。\r\n发版时请把 Launcher.exe 作为附件传上去。";
                        return info;
                    }
                    info.Ok = true;
                    return info;
                }
            }
            catch (WebException we)
            {
                HttpWebResponse r = we.Response as HttpWebResponse;
                if (r != null && (int)r.StatusCode == 404)
                {
                    // 再确认一次仓库本身能不能读：能读说明是"没发过 Release"，读不到才是私有/不存在
                    bool repoOk = apiOverride != null && apiOverride.Trim().Length > 0
                                  ? false
                                  : RepoReadable(repo, gitee);
                    if (repoOk)
                    {
                        info.Error = "仓库可以访问，但还没有发布过发行版（Release）。\r\n\r\n" +
                                     "发一个就行：仓库右侧「创建发行版」→\r\n" +
                                     "  标签填 v" + CurrentVersion + "（新建标签）→\r\n" +
                                     "  把 Launcher.exe 拖到「附加二进制文件」→ 发布发行版\r\n\r\n" +
                                     "仓库：" + repo;
                    }
                    else
                    {
                        info.Error = "找不到发布信息（404）。\r\n\r\n" +
                                     "常见原因：\r\n" +
                                     "· 仓库是私有的 —— " + siteName + " 对未登录请求一律返回 404\r\n" +
                                     "· 仓库名写错了\r\n" +
                                     "· 还没有发布过 Release\r\n\r\n" +
                                     "来源：" + siteName + "  仓库：" + repo;
                    }
                }
                else if (r != null)
                {
                    info.Error = "服务器返回 " + (int)r.StatusCode + " " + r.StatusDescription;
                }
                else
                {
                    info.Error = "网络不通或超时：\r\n" + we.Message;
                }
                return info;
            }
            catch (Exception ex)
            {
                info.Error = "检查更新出错：\r\n" + ex.Message;
                return info;
            }
        }

        // 仓库本身是否公开可读（用来区分"私有"和"还没发版"）
        private static bool RepoReadable(string repo, bool gitee)
        {
            string url = gitee
                ? "https://gitee.com/api/v5/repos/" + repo
                : "https://api.github.com/repos/" + repo;
            try
            {
                HttpWebRequest req = (HttpWebRequest)WebRequest.Create(url);
                req.UserAgent = "Launcher-Updater/" + CurrentVersion;
                req.Timeout = 8000;
                req.ReadWriteTimeout = 8000;
                using (HttpWebResponse resp = (HttpWebResponse)req.GetResponse())
                {
                    return (int)resp.StatusCode == 200;
                }
            }
            catch { return false; }
        }

        // 同步下载到 dest，progress(已下载, 总长度)
        public static bool Download(string url, string dest, Action<long, long> progress, out string err)
        {
            err = "";
            try
            {
                HttpWebRequest req = (HttpWebRequest)WebRequest.Create(url);
                req.UserAgent = "Launcher-Updater/" + CurrentVersion;
                req.Timeout = 20000;
                req.ReadWriteTimeout = 30000;
                req.AutomaticDecompression = DecompressionMethods.GZip;

                using (HttpWebResponse resp = (HttpWebResponse)req.GetResponse())
                using (Stream net = resp.GetResponseStream())
                using (FileStream fs = new FileStream(dest, FileMode.Create, FileAccess.Write, FileShare.None))
                {
                    long total = resp.ContentLength;
                    byte[] buf = new byte[64 * 1024];
                    long done = 0;
                    int n;
                    while ((n = net.Read(buf, 0, buf.Length)) > 0)
                    {
                        fs.Write(buf, 0, n);
                        done += n;
                        if (progress != null) progress(done, total);
                    }
                    fs.Flush();
                    if (done < 10000)
                    {
                        err = "下载回来的文件太小（" + done + " 字节），可能不是有效的程序。";
                        return false;
                    }
                }
                return true;
            }
            catch (Exception ex)
            {
                err = ex.Message;
                return false;
            }
        }

        // 写一个替换脚本并启动它：脚本等本进程退出后覆盖 exe，再拉起新版本
        public static bool LaunchInstaller(string newExe, string self, out string err)
        {
            err = "";
            string selfName = Path.GetFileName(self);
            string bat = Path.Combine(Path.GetDirectoryName(newExe), "apply_update.cmd");

            StringBuilder sb = new StringBuilder();
            sb.AppendLine("@echo off");
            sb.AppendLine("chcp 936 >nul 2>nul");
            sb.AppendLine(":wait");
            sb.AppendLine("tasklist /fi \"imagename eq " + selfName + "\" 2>nul | find /i \"" + selfName + "\" >nul");
            sb.AppendLine("if not errorlevel 1 (");
            sb.AppendLine("  ping -n 2 127.0.0.1 >nul");
            sb.AppendLine("  goto wait");
            sb.AppendLine(")");
            sb.AppendLine("copy /y \"" + newExe + "\" \"" + self + "\" >nul");
            sb.AppendLine("if errorlevel 1 (");
            sb.AppendLine("  echo Update failed: cannot write to " + self);
            sb.AppendLine("  pause");
            sb.AppendLine("  exit /b 1");
            sb.AppendLine(")");
            sb.AppendLine("start \"\" \"" + self + "\"");
            sb.AppendLine("del \"%~f0\"");

            try
            {
                // 用系统 ANSI 写，cmd 按本地代码页读，中文路径不会乱码
                File.WriteAllText(bat, sb.ToString(), Encoding.Default);
                ProcessStartInfo psi = new ProcessStartInfo("cmd.exe", "/c \"" + bat + "\"");
                psi.CreateNoWindow = true;
                psi.WindowStyle = ProcessWindowStyle.Hidden;
                psi.UseShellExecute = false;
                Process.Start(psi);
                return true;
            }
            catch (Exception ex)
            {
                err = ex.Message;
                return false;
            }
        }
    }

    // 下载进度窗：跟着主题色，不抢焦点
    internal class UpdateProgressForm : Form
    {
        private ProgressBar _bar;
        private Label _label;
        private float _scale;

        public UpdateProgressForm(string title, string text, float scale)
        {
            _scale = scale;
            Text = title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;
            ControlBox = false;
            BackColor = Theme.Bg;
            Font = new Font("Microsoft YaHei UI", 9f);
            ClientSize = new Size(S(400), S(132));

            _label = new Label();
            _label.Text = text;
            _label.ForeColor = Theme.Text;
            _label.SetBounds(S(18), S(18), ClientSize.Width - S(36), S(24));
            Controls.Add(_label);

            _bar = new ProgressBar();
            _bar.Minimum = 0;
            _bar.Maximum = 100;
            _bar.Value = 0;
            _bar.SetBounds(S(18), S(52), ClientSize.Width - S(36), S(18));
            Controls.Add(_bar);

            Label hint = new Label();
            hint.Text = "下载完成后会自动关闭面板、替换程序并重新打开";
            hint.ForeColor = Theme.SubText;
            hint.SetBounds(S(18), S(82), ClientSize.Width - S(36), S(22));
            Controls.Add(hint);
        }

        private int S(int v) { return (int)(v * _scale); }

        public void SetProgress(long done, long total)
        {
            if (IsDisposed) return;
            if (InvokeRequired)
            {
                try { BeginInvoke(new Action<long, long>(SetProgress), done, total); }
                catch { }
                return;
            }
            int pct = 0;
            if (total > 0) pct = (int)(done * 100 / total);
            if (pct < 0) pct = 0;
            if (pct > 100) pct = 100;
            _bar.Value = pct;
            string size = (done / 1024) + " KB";
            if (total > 0) size += " / " + (total / 1024) + " KB";
            _label.Text = "正在下载新版本…  " + pct + "%   " + size;
        }
    }

    internal class PromptDialog : Form
    {
        private TextBox _box;

        public string Value
        {
            get
            {
                string v = _box.Text;
                return v == null ? "" : v.Trim();
            }
        }

        public PromptDialog(string title, string label, string initial, float scale)
        {
            Text = title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;
            BackColor = Theme.Bg;
            Font = new Font("Microsoft YaHei UI", 9f);
            ClientSize = new Size((int)(370 * scale), (int)(152 * scale));

            Label lb = new Label();
            lb.Text = label;
            lb.ForeColor = Theme.Text;
            lb.SetBounds((int)(16 * scale), (int)(16 * scale), ClientSize.Width - (int)(32 * scale), (int)(20 * scale));
            Controls.Add(lb);

            _box = new TextBox();
            _box.Text = initial;
            _box.BackColor = Theme.Card;
            _box.ForeColor = Theme.Text;
            _box.Font = new Font("Microsoft YaHei UI", 9.5f);
            _box.SetBounds((int)(16 * scale), (int)(44 * scale),
                ClientSize.Width - (int)(32 * scale), (int)(26 * scale));
            Controls.Add(_box);

            Button ok = new Button();
            ok.Text = "确定";
            ok.DialogResult = DialogResult.OK;
            ok.SetBounds(ClientSize.Width - (int)(200 * scale), (int)(Mt(96, scale)),
                (int)(86 * scale), (int)(30 * scale));
            Controls.Add(ok);

            Button cancel = new Button();
            cancel.Text = "取消";
            cancel.DialogResult = DialogResult.Cancel;
            cancel.SetBounds(ClientSize.Width - (int)(106 * scale), (int)(96 * scale),
                (int)(90 * scale), (int)(30 * scale));
            Controls.Add(cancel);

            AcceptButton = ok;
            CancelButton = cancel;
            _box.SelectAll();
        }

        private static int Mt(int v, float scale) { return (int)(v * scale); }
    }

    // ======================= 拖动跟随窗口 =======================
    internal class DragGhost : Form
    {
        private Bitmap _icon;
        private int _iconPx;
        private string _text;
        private float _scale;

        public DragGhost(Bitmap icon, int iconPx, string text, float scale)
        {
            _icon = icon;
            _iconPx = iconPx;
            _text = text;
            _scale = scale;

            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            TopMost = true;
            BackColor = Theme.Bg;
            Opacity = 0.85;
            DoubleBuffered = true;
            Font = new Font("Microsoft YaHei UI", 8.5f);
            Size = new Size(S(100), S(98));
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint |
                     ControlStyles.UserPaint, true);
        }

        private int S(int v) { return (int)Math.Round(v * _scale); }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams cp = base.CreateParams;
                cp.ExStyle |= 0x00000080;   // WS_EX_TOOLWINDOW，不占任务栏
                cp.ExStyle |= 0x08000000;   // WS_EX_NOACTIVATE，不抢焦点
                return cp;
            }
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.Clear(Theme.Bg);

            Rectangle r = new Rectangle(0, 0, Width - 1, Height - 1);
            using (GraphicsPath p = DrawUtil.Round(r, S(10)))
            {
                using (SolidBrush b = new SolidBrush(Theme.Card)) g.FillPath(b, p);
                using (Pen pen = new Pen(Theme.Accent, 1.6f)) g.DrawPath(pen, p);
            }

            if (_icon != null)
            {
                int ix = (Width - _iconPx) / 2;
                g.DrawImage(_icon, new Rectangle(ix, S(8), _iconPx, _iconPx));
            }

            int top = S(8) + _iconPx + S(5);
            Rectangle tr = new Rectangle(S(5), top, Width - S(10), Height - top - S(2));
            if (tr.Height < 10) tr.Height = 10;
            TextRenderer.DrawText(g, _text, Font, tr, Theme.Text,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.Top | TextFormatFlags.WordBreak |
                TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }
    }

    // ======================= 滚轮转发 =======================
    internal class WheelFilter : IMessageFilter
    {
        private Control _area;
        private float _scale;
        private Action<int> _scroll;

        public WheelFilter(Control area, float scale, Action<int> scroll)
        {
            _area = area;
            _scale = scale;
            _scroll = scroll;
        }

        public bool PreFilterMessage(ref Message m)
        {
            if (m.Msg != 0x020A) return false;
            if (_area == null || !_area.IsHandleCreated) return false;

            Point screen = Cursor.Position;
            if (!_area.RectangleToScreen(_area.ClientRectangle).Contains(screen)) return false;

            long wp = m.WParam.ToInt64();
            int delta = (short)((wp >> 16) & 0xFFFF);
            if (delta == 0) return false;

            int step = (int)(88 * _scale);
            int nv = -Math.Sign(delta) * step;
            if (_scroll != null) _scroll(nv);
            return true;
        }
    }

    // ======================= 主窗体 =======================
    internal class MainForm : Form
    {
        private const string PhText = "搜索软件名…";

        private float _scale = 1f;
        private Config _cfg;
        private string _appDir;
        private string _cfgPath;
        private string _appsDir;

        private List<AppEntry> _all = new List<AppEntry>();
        // 开始菜单扫描结果缓存，来回切页面不用重扫
        private List<AppEntry> _sysCache;
        // 当前页面：0 = 我的（Apps 文件夹），1 = 系统（开始菜单）
        private int _page;
        private Dictionary<string, Bitmap> _iconCache = new Dictionary<string, Bitmap>(StringComparer.OrdinalIgnoreCase);
        private Dictionary<string, byte[]> _iconStore = new Dictionary<string, byte[]>(StringComparer.OrdinalIgnoreCase);
        private Dictionary<string, string> _iconKeys = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        private string _iconStorePath;
        private int _iconStoreDirty;
        private Dictionary<string, IconTile> _tileMap = new Dictionary<string, IconTile>(StringComparer.OrdinalIgnoreCase);
        private readonly object _bgLock = new object();
        private HashSet<string> _bgQueued = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        private Queue<IconJob> _iconJobs = new Queue<IconJob>();
        private const int MaxIconWorkers = 8;
        private int _workerCount;

        private class IconJob
        {
            public string Path;
            public int Px;
            public IconJob(string p, int px) { Path = p; Px = px; }
        }

        private Panel _header;
        private TitleBar _titleBar;
        private Panel _flow;
        private Panel _canvas;
        private ScrollThumb _scrollBar;
        private SearchBox _searchBox;
        private TextBox _search;
        private IconButton _btnRefresh;
        private IconButton _btnFolder;
        private IconButton _btnMore;
        private ViewButton _viewBtn;
        private IconButton _searchBtn;
        // 搜索栏平时收起，只留一个放大镜按钮
        private bool _searchOpen;
        private ToolTip _tip;

        private System.Windows.Forms.Timer _debounce;
        private FileSystemWatcher _watcher;
        private bool _suppressSearch;

        private int _rzMode;
        private Point _rzStartCursor;
        private Rectangle _rzStartBounds;
        private bool _closingForRestart;
        // 只有托盘里的「退出」才真的结束进程，其余关闭动作都是收起
        private bool _reallyQuit;
        private bool _updateChecking;
        private Updater.UpdateInfo _pendingUpdate;   // 查到的、还没装的新版本
        // 命令行 --silent（开机启动）：不弹面板，只驻留托盘
        internal static bool StartSilent;

        private IconTile _dragTile;
        private IconTile _lastLaunchTile;

        // 托盘图标
        private NotifyIcon _tray;

        // 贴边自动收起
        private System.Windows.Forms.Timer _edgeTimer;
        private bool _edgeHidden;          // 现在是不是收成一条了
        private int _edgeSide;             // -1 左 / 1 右 / -2 上 / 2 下
        // 收起成细条时被临时藏起来的控件，展开时按原样放回
        private System.Collections.Generic.List<Control> _stripHidden;
        private Rectangle _edgeOpenBounds; // 展开时的完整矩形
        private int _edgeLeaveTick;        // 鼠标离开的时刻，用来做延时收起
        private bool _edgeArmed;           // 鼠标进过面板后才允许自动收起（避免刚启动就收）
        private bool _edgeSuppress;        // 程序自己在改 Bounds，别当成用户拖窗
        // 展开 / 收起的滑动动画
        private System.Windows.Forms.Timer _edgeAnim;
        private bool _edgeAnimating;
        private Rectangle _animFrom, _animTo;
        private int _animTick;
        private int _animStartTick;
        private bool _animExpand;
        /// 多选时的锚点（Shift 范围选择的起点）
        private IconTile _selAnchor;
        private int _lastLaunchTick;
        private int _dropIndex = -1;
        private IconTile _dropTargetTile;
        private bool _dropAfter;
        private bool _dragArmed;
        private bool _dragMoved;
        private Point _dragOrigin;
        private Point _pressPoint;
        private DragGhost _ghost;
        private Panel _dropBar;

        public MainForm()
        {
            _appDir = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
            _cfgPath = Path.Combine(_appDir, "panel.cfg");
            _scale = ComputeScale();
            _cfg = Config.Load(_cfgPath);
            IconTile.SingleClickOpen = _cfg.SingleClick;

            // 图标缓存：一个 icons.dat 文件，读一次就能把上次的图标全部拿回来
            _iconStorePath = Path.Combine(_appDir, "icons.dat");
            _iconStore = IconStore.Load(_iconStorePath);

            _appsDir = _cfg.Folder;
            if (!Path.IsPathRooted(_appsDir))
                _appsDir = Path.Combine(_appDir, _appsDir);
            try { if (!Directory.Exists(_appsDir)) Directory.CreateDirectory(_appsDir); }
            catch { }

            BuildUi();
            LoadEntries();
            Render();
            UpdateViewLabel();
            SetupWatcher();
            Application.AddMessageFilter(new WheelFilter(_flow, _scale, ScrollBy));

            // 窗口先出来，剩下的图标和破损检查放到后台，不挡启动
            Shown += delegate { StartBackgroundWork(); };
        }

        private float ComputeScale()
        {
            try
            {
                using (Graphics g = CreateGraphics())
                {
                    float s = g.DpiX / 96f;
                    if (s < 0.9f) s = 0.9f;
                    if (s > 3f) s = 3f;
                    return s;
                }
            }
            catch { return 1f; }
        }

        private int S(int v) { return (int)Math.Round(v * _scale); }

        // ---------- UI ----------
        private void BuildUi()
        {
            SuspendLayout();

            Text = "菜单";
            AutoScaleMode = AutoScaleMode.None;
            BackColor = Theme.Bg;
            DoubleBuffered = true;
            Font = new Font("Microsoft YaHei UI", 9f);
            StartPosition = FormStartPosition.CenterScreen;
            Icon = AppIcon.Create();
            AllowDrop = true;
            KeyPreview = true;
            // 任务栏不占位置：控制入口统一放在通知区域（托盘图标关了才回退到任务栏按钮）
            ShowInTaskbar = false;

            // 一体化窗口：去掉系统标题栏和边框，标题栏自己画
            FormBorderStyle = FormBorderStyle.None;
            // 设了 None 之后 WinForms 会把这两个开关关掉，要显式打回来，
            // 否则点任务栏图标不会收起，WindowState = Minimized 也会失效
            MinimizeBox = true;
            MaximizeBox = true;
            // 四周都留 5px 给窗体自己，鼠标落在这一圈才能拖边框改大小（顶部也因此能拖）
            Padding = new Padding(S(5));

            // 无边框窗口：自己处理拖边缩放（边缘 5px 落在窗体自身，事件能收到）
            MouseDown += OnFormMouseDown;
            MouseMove += OnFormMouseMove;
            MouseUp += OnFormMouseUp;
            MouseLeave += delegate
            {
                if (_rzMode == RZ_NONE) Cursor = Cursors.Default;
            };

            Rectangle wa = Screen.PrimaryScreen.WorkingArea;
            int defW = Math.Min(S(560), (int)(wa.Width * 0.9));
            int defH = Math.Min(S(600), (int)(wa.Height * 0.85));
            ClientSize = new Size(defW, defH);
            MinimumSize = new Size(S(340), S(300));

            _tip = new ToolTip();
            _tip.InitialDelay = 600;
            _tip.AutoPopDelay = 12000;

            // 主体（普通 Panel + 内层画布，滚动由自绘滚动条控制）
            _flow = new Panel();
            _flow.Dock = DockStyle.Fill;
            _flow.BackColor = Theme.Bg;
            _flow.Padding = new Padding(S(16), S(2), S(16), S(14));
            _flow.AllowDrop = true;
            _flow.Cursor = Cursors.Default;
            _flow.DragEnter += OnDragEnter;
            _flow.DragDrop += OnDragDrop;
            _flow.MouseClick += delegate { ClearSelection(); };
            _flow.SizeChanged += delegate { RelayoutFlow(); };
            _flow.MouseWheel += delegate(object s, MouseEventArgs e) { ScrollBy(-e.Delta); };
            DrawUtil.SetDoubleBuffered(_flow);
            Controls.Add(_flow);

            int pad = _flow.Padding.Horizontal;
            _canvas = new Panel();
            _canvas.BackColor = Theme.Bg;
            _canvas.Cursor = Cursors.Default;
            _canvas.AllowDrop = true;
            _canvas.DragEnter += OnDragEnter;
            _canvas.DragDrop += OnDragDrop;
            _canvas.MouseClick += delegate { ClearSelection(); };
            _canvas.Left = _flow.Padding.Left;
            _canvas.Top = _flow.Padding.Top;
            _canvas.Width = Math.Max(S(80), _flow.ClientSize.Width - pad);
            _canvas.Height = 0;
            DrawUtil.SetDoubleBuffered(_canvas);
            _flow.Controls.Add(_canvas);

            // 顶栏
            _header = new Panel();
            _header.Dock = DockStyle.Top;
            _header.Height = S(62);
            _header.BackColor = Theme.Bg;
            _header.Cursor = Cursors.Default;
            _header.Paint += HeaderPaint;
            Controls.Add(_header);

            // 自定义标题栏（要最后加，Dock 才会排在最上面）
            _titleBar = new TitleBar(_scale, AppIcon.Create().ToBitmap());
            _titleBar.Dock = DockStyle.Top;
            _titleBar.SysFirst = _cfg.SysFirst;
            _titleBar.Font = new Font("Microsoft YaHei UI", 9f);
            _titleBar.Cursor = Cursors.Default;
            _titleBar.BadgeClick += delegate { OnUpdateBadgeClick(); };
            _titleBar.MinClick += delegate
            {
                // 任务栏没有按钮了，最小化等于“消失”：开着贴边收起就收成一条线，否则才真最小化
                if (_cfg.EdgeHide)
                {
                    try
                    {
                        Rectangle warea = Screen.FromControl(this).WorkingArea;
                        Rectangle b = Bounds;
                        if (b.Bottom < warea.Bottom - S(2) && b.Top > warea.Top + S(2))
                            Bounds = new Rectangle(b.Left, warea.Bottom - b.Height, b.Width, b.Height);
                        CollapseToEdge();
                        return;
                    }
                    catch { }
                }
                WindowState = FormWindowState.Minimized;
            };
            _titleBar.MaxClick += delegate
            {
                WindowState = (WindowState == FormWindowState.Maximized)
                    ? FormWindowState.Normal : FormWindowState.Maximized;
                SyncMaximizedState();
            };
            _titleBar.CloseClick += delegate
            {
                // 关闭按钮不真退出：开着贴边收起就收成一条线，否则躲进托盘
                if (_cfg.EdgeHide)
                {
                    try
                    {
                        Rectangle warea = Screen.FromControl(this).WorkingArea;
                        Rectangle b = Bounds;
                        if (b.Bottom < warea.Bottom - S(2) && b.Top > warea.Top + S(2))
                            Bounds = new Rectangle(b.Left, warea.Bottom - b.Height, b.Width, b.Height);
                        _edgeArmed = true;
                        CollapseToEdge();
                        return;
                    }
                    catch { }
                }
                Hide();
            };
            _titleBar.PageChanged += delegate { SwitchPage(_titleBar.Page); };
            Controls.Add(_titleBar);

            _searchBox = new SearchBox(_scale);
            _searchBox.Height = S(36);
            _searchBox.Cursor = Cursors.Default;
            _header.Controls.Add(_searchBox);
            _search = _searchBox.Box;

            _search.Text = PhText;
            _search.ForeColor = Theme.SubText;
            _search.GotFocus += delegate
            {
                if (_search.Text == PhText)
                {
                    _suppressSearch = true;
                    _search.Text = "";
                    _search.ForeColor = Theme.Text;
                    _suppressSearch = false;
                }
            };
            _search.LostFocus += delegate
            {
                if (_search.Text.Trim().Length == 0 || _search.Text == PhText)
                {
                    // 空着离开就恢复占位并收起，回到只有放大镜按钮的状态
                    CloseSearch();
                }
            };
            _search.TextChanged += delegate
            {
                if (_suppressSearch) return;
                _searchBox.SetClearVisible(_search.Text.Length > 0 && _search.Text != PhText);
                Render();
            };
            _search.KeyDown += OnSearchKeyDown;

            _searchBox.ClearClicked += delegate { CloseSearch(); };

            _btnRefresh = new IconButton(IconKind.Refresh, _scale);
            _btnRefresh.Click += delegate { Rebuild(); };
            _header.Controls.Add(_btnRefresh);

            _btnFolder = new IconButton(IconKind.Folder, _scale);
            _btnFolder.Click += delegate { OpenFolder(); };
            _header.Controls.Add(_btnFolder);

            _btnMore = new IconButton(IconKind.More, _scale);
            _btnMore.Click += delegate { ShowMoreMenu(); };
            _header.Controls.Add(_btnMore);

            // 仅系统页显示：视图切换（字母 / 类别 / 网格 / 列表）
            _viewBtn = new ViewButton(_scale);
            _viewBtn.Visible = false;
            _viewBtn.Click += delegate { ShowViewMenu(); };
            _tip.SetToolTip(_viewBtn, "切换当前页的显示方式");
            _header.Controls.Add(_viewBtn);

            _header.Resize += delegate { LayoutHeader(); };
            _tip.SetToolTip(_btnRefresh, "刷新面板");
            _tip.SetToolTip(_btnFolder, "打开快捷方式文件夹");
            _tip.SetToolTip(_btnMore, "更多");

            // 搜索按钮：搜索栏收起时显示，点一下展开
            _searchBtn = new IconButton(IconKind.Search, _scale);
            _searchBtn.Click += delegate { OpenSearch(); };
            _tip.SetToolTip(_searchBtn, "搜索");
            _header.Controls.Add(_searchBtn);

            // 底部状态栏已移除

            DragEnter += OnDragEnter;
            DragDrop += OnDragDrop;
            KeyDown += OnFormKeyDown;

            // 位置（真正应用到 OnLoad，句柄就绪后再定位更可靠）

            // 拖动时的插入位置指示条
            _dropBar = new Panel();
            _dropBar.BackColor = Theme.Accent;
            _dropBar.Visible = false;
            _dropBar.Width = S(3);
            Controls.Add(_dropBar);
            _dropBar.BringToFront();

            // 自绘悬浮滚动条
            _scrollBar = new ScrollThumb(_scale);
            _scrollBar.ValueChanged += delegate { SetScroll(_scrollBar.Value); };
            _scrollBar.Wheeled += delegate(object s, MouseEventArgs e) { ScrollBy(-e.Delta); };
            Controls.Add(_scrollBar);
            _scrollBar.BringToFront();

            LayoutHeader();
            ResumeLayout();
        }

        // ---------- 托盘图标 ----------
        private void SetupTray()
        {
            try
            {
                _tray = new NotifyIcon();
                _tray.Icon = AppIcon.Create();
                _tray.Text = "快捷启动面板";
                _tray.Visible = _cfg.TrayIcon;
                _tray.DoubleClick += delegate { ShowPanel(); };

                ContextMenuStrip cm = new ContextMenuStrip();
                cm.Renderer = new ThemeRenderer();
                cm.ShowImageMargin = false;
                cm.Font = new Font("Microsoft YaHei UI", 9f);

                cm.Items.Add("显示面板", null, delegate { ShowPanel(); });

                ToolStripMenuItem edge = new ToolStripMenuItem("贴边自动收起");
                edge.Checked = _cfg.EdgeHide;
                edge.Click += delegate
                {
                    _cfg.EdgeHide = !_cfg.EdgeHide;
                    _cfg.Save(_cfgPath);
                    edge.Checked = _cfg.EdgeHide;
                    ApplyEdgeHideMode();
                };
                cm.Items.Add(edge);

                ToolStripMenuItem boot = new ToolStripMenuItem("开机启动");
                boot.Checked = AutoStartEnabled();
                boot.Click += delegate
                {
                    bool on = !AutoStartEnabled();
                    SetAutoStart(on);
                    _cfg.AutoStart = on;
                    _cfg.Save(_cfgPath);
                    boot.Checked = on;
                };
                cm.Items.Add(boot);

                ToolStripMenuItem keep = new ToolStripMenuItem("在任务栏通知区域显示");
                keep.Checked = _cfg.TrayIcon;
                keep.Click += delegate
                {
                    // 取消勾选就把图标收起来（这之后只能从程序界面再打开）
                    _cfg.TrayIcon = !_cfg.TrayIcon;
                    _cfg.Save(_cfgPath);
                    _tray.Visible = _cfg.TrayIcon;
                    keep.Checked = _cfg.TrayIcon;
                    // 托盘图标关掉了，任务栏得留个入口，不然面板收起来就找不回来了
                    ShowInTaskbar = !_cfg.TrayIcon;
                };
                cm.Items.Add(keep);

                cm.Items.Add(new ToolStripSeparator());
                cm.Items.Add("退出", null, delegate { QuitApp(); });
                _tray.ContextMenuStrip = cm;
            }
            catch { }
        }

        private void ShowPanel()
        {
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
            Show();
            Activate();
            if (_edgeHidden) ExpandFromEdge();
        }

        private void QuitApp()
        {
            _reallyQuit = true;
            // 真退出时先把守护进程停掉，否则它会把我们重新拉起来
            try { Program.StopWatchdog(); } catch { }
            try { if (_tray != null) { _tray.Visible = false; _tray.Dispose(); _tray = null; } }
            catch { }
            Close();
        }

        // ---------- 开机启动（HKCU 的 Run 项，不需要管理员） ----------
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string RunName = "Launcher";

        private static string ExePathForRun()
        {
            // 开机启动带 --silent：开机时不弹面板，只驻留在托盘
            return "\"" + Assembly.GetExecutingAssembly().Location + "\" --silent";
        }

        private static bool AutoStartEnabled()
        {
            try
            {
                using (RegistryKey k = Registry.CurrentUser.OpenSubKey(RunKey, false))
                {
                    if (k == null) return false;
                    string v = k.GetValue(RunName) as string;
                    return !string.IsNullOrEmpty(v);
                }
            }
            catch { return false; }
        }

        private static void SetAutoStart(bool on)
        {
            try
            {
                using (RegistryKey k = Registry.CurrentUser.CreateSubKey(RunKey))
                {
                    if (k == null) return;
                    if (on) k.SetValue(RunName, ExePathForRun());
                    else k.DeleteValue(RunName, false);
                }
            }
            catch { }
        }

        // ---------- 贴边自动收起 ----------
        private void ApplyEdgeHideMode()
        {
            if (_cfg.EdgeHide)
            {
                if (_edgeTimer == null)
                {
                    _edgeTimer = new System.Windows.Forms.Timer();
                    _edgeTimer.Interval = 60;
                    _edgeTimer.Tick += delegate { EdgeTick(); };
                }
                _edgeTimer.Start();
            }
            else
            {
                if (_edgeTimer != null) _edgeTimer.Stop();
                if (_edgeHidden) ExpandFromEdge();
            }
        }

        private void SyncTrayMenu()
        {
            if (_tray == null || _tray.ContextMenuStrip == null) return;
            foreach (ToolStripItem it in _tray.ContextMenuStrip.Items)
            {
                ToolStripMenuItem mi = it as ToolStripMenuItem;
                if (mi == null) continue;
                if (mi.Text == "贴边自动收起") mi.Checked = _cfg.EdgeHide;
                else if (mi.Text == "开机启动") mi.Checked = AutoStartEnabled();
                else if (mi.Text == "在任务栏通知区域显示") mi.Checked = _cfg.TrayIcon;
            }
        }

        private void EdgeTick()
        {
            try
            {
                if (!_cfg.EdgeHide || WindowState != FormWindowState.Normal) return;
                if (!Visible) return;
                if (_rzMode != RZ_NONE) return;
                if (_edgeAnimating)
                {
                    // 动画定时器意外停了、或者卡太久，就直接收尾，别把界面留在半路
                    bool stalled = _edgeAnim == null || !_edgeAnim.Enabled
                                   || Environment.TickCount - _animStartTick > 1200;
                    if (stalled)
                    {
                        try { if (_edgeAnim != null) _edgeAnim.Stop(); } catch { }
                        _edgeAnimating = false;
                        if (_animTo.Width > 0 && _animTo.Height > 0) Bounds = _animTo;
                        FinishEdgeAnim();
                    }
                    return;
                }
                IdleTrimTick();

                // 自己的菜单正开着（鼠标必然在面板外），这时不能收，不然菜单还开着面板先没了
                if (CursorOverMenu(Cursor.Position))
                {
                    _edgeLeaveTick = 0;
                    return;
                }

                Rectangle wa = Screen.FromControl(this).WorkingArea;
                Point cur = Cursor.Position;

                if (_edgeHidden)
                {
                    // 自愈：处于「收起」状态，窗口却是整块面板那么大（比如中途改过位置），先恢复界面
                    if (_stripHidden != null && Width > S(200) && Height > S(200))
                    {
                        LeaveStripState();
                        return;
                    }
                    // 只在这条细线附近唤出：整条屏幕边都算会更烦人（任务栏一带乱开）
                    if (WakeZone().Contains(cur)) ExpandFromEdge();
                    return;
                }

                // 自愈：万一动画被打断，界面被留在「全黑 + 控件全藏」的状态，这里放出来
                if (_stripHidden != null)
                {
                    foreach (Control c in _stripHidden) c.Visible = true;
                    _stripHidden = null;
                    BackColor = Theme.Bg;
                    try { PerformLayout(); LayoutHeader(); } catch { }
                    try { ApplyRoundRegion(); } catch { }
                    Invalidate();
                }

                // 已在展开状态且贴着边：鼠标离开一会儿就收
                bool touchingEdge = (Left <= wa.Left + S(2)) || (Right >= wa.Right - S(2))
                                 || (Top <= wa.Top + S(2)) || (Bottom >= wa.Bottom - S(2));
                if (!touchingEdge)
                {
                    _edgeLeaveTick = 0;
                    return;
                }

                // 面板里、或者就停在贴边那条细线（唤出区）上都算「没离开」：
                // 否则鼠标压在边缘上会来回触发"展开→立刻收起→又展开"
                bool inside = Bounds.Contains(cur) || StayZone().Contains(cur);
                if (inside)
                {
                    _edgeArmed = true;      // 鼠标进过面板，之后离开才自动收起
                    _edgeLeaveTick = 0;
                }
                else
                {
                    if (_edgeLeaveTick == 0) _edgeLeaveTick = Environment.TickCount;
                    else if (_edgeArmed && Environment.TickCount - _edgeLeaveTick > 220) CollapseToEdge();
                }
            }
            catch { }
        }

        // 当前贴的是哪条边（0 = 没贴边）
        private int CurrentEdgeSide()
        {
            if (_edgeSide != 0) return _edgeSide;
            try
            {
                Rectangle wa = Screen.FromControl(this).WorkingArea;
                if (Left <= wa.Left + S(2)) return -1;
                if (Right >= wa.Right - S(2)) return 1;
                if (Top <= wa.Top + S(2)) return -2;
                if (Bottom >= wa.Bottom - S(2)) return 2;
            }
            catch { }
            return 0;
        }

        // 收起时那条细线的矩形
        private Rectangle StripRect()
        {
            int side = CurrentEdgeSide();
            if (side == 0) return Rectangle.Empty;
            try
            {
                Rectangle wa = Screen.FromControl(this).WorkingArea;
                int g = S(3);
                Rectangle ob = _edgeOpenBounds;
                if (ob.Width < S(200) || ob.Height < S(200)) ob = Bounds;
                if (side == -1) return new Rectangle(wa.Left, ob.Top, g, ob.Height);
                if (side == 1) return new Rectangle(wa.Right - g, ob.Top, g, ob.Height);
                if (side == -2) return new Rectangle(ob.Left, wa.Top, ob.Width, g);
                return new Rectangle(ob.Left, wa.Bottom - g, ob.Width, g);
            }
            catch { return Rectangle.Empty; }
        }

        // 唤出区：贴着细条才算，鼠标蹭到才展开
        private Rectangle WakeZone()
        {
            Rectangle s = StripRect();
            if (s == Rectangle.Empty) return Rectangle.Empty;
            if (_edgeSide == -1 || _edgeSide == 1) s.Inflate(S(5), S(3));
            else s.Inflate(S(3), S(5));
            return s;
        }

        // 保持区：比唤出区大得多。鼠标停在细条外侧那圈（比如任务栏一带）也算「还在用」，
        // 不自动收起 —— 否则贴着边缘时会出现展开→收起→又展开的来回抖动
        private Rectangle StayZone()
        {
            Rectangle s = StripRect();
            if (s == Rectangle.Empty) return Rectangle.Empty;
            if (_edgeSide == -1 || _edgeSide == 1) s.Inflate(S(26), S(6));
            else s.Inflate(S(6), S(26));
            return s;
        }

        private void CollapseToEdge()
        {
            try
            {
                if (_edgeHidden || _edgeAnimating) return;
                Rectangle wa = Screen.FromControl(this).WorkingArea;
                // 左 / 右 优先，其次 上 / 下
                if (Left <= wa.Left + S(2)) _edgeSide = -1;
                else if (Right >= wa.Right - S(2)) _edgeSide = 1;
                else if (Top <= wa.Top + S(2)) _edgeSide = -2;
                else if (Bottom >= wa.Bottom - S(2)) _edgeSide = 2;
                else return;

                _edgeOpenBounds = Bounds;
                _edgeHidden = true;
                _edgeSuppress = true;
                int g = S(3);
                // 收成一条时不能有最小尺寸限制，也别裁圆角（窄条会被圆角吃光）
                MinimumSize = Size.Empty;
                if (Region != null) { Region old = Region; Region = null; old.Dispose(); }

                // 界面整块收起来，只留一条纯色细线；否则被压扁的控件会挤成一个小胶囊
                _stripHidden = new System.Collections.Generic.List<Control>();
                foreach (Control c in Controls)
                {
                    if (c.Visible) { _stripHidden.Add(c); c.Visible = false; }
                }
                BackColor = Color.Black;

                Rectangle b = Bounds;
                Rectangle target;
                if (_edgeSide == -1 || _edgeSide == 1)
                {
                    // 竖条：细，长度跟着窗口整条边
                    int x = (_edgeSide < 0) ? wa.Left : wa.Right - g;
                    target = new Rectangle(x, b.Top, g, b.Height);
                }
                else
                {
                    int y = (_edgeSide < 0) ? wa.Top : wa.Bottom - g;
                    target = new Rectangle(b.Left, y, b.Width, g);
                }

                // 系统圆角（DWMWCP_ROUND）会把这条 3px 细条的两端和上下边裁掉，
                // 看起来就是发虚的圆头胶囊；收成一条时必须关掉圆角
                try
                {
                    int noRound = 1;   // DWMWCP_DONOTROUND
                    DwmSetWindowAttribute(Handle, 33, ref noRound, 4);
                }
                catch { }

                // 细条浮在所有窗口之上
                try { TopMost = true; } catch { }

                // 滑过去收成一条
                AnimateEdgeTo(target, false);
            }
            catch (Exception) { _edgeHidden = false; }
            finally { _edgeSuppress = false; }
        }

        // ---------- 展开 / 收起的滑动动画 ----------
        private void AnimateEdgeTo(Rectangle target, bool expanding)
        {
            _animFrom = Bounds;
            _animTo = target;
            _animExpand = expanding;
            _animTick = 0;
            if (_animFrom == _animTo)
            {
                Bounds = target;
                FinishEdgeAnim();
                return;
            }
            if (_edgeAnim == null)
            {
                _edgeAnim = new System.Windows.Forms.Timer();
                _edgeAnim.Interval = 14;
                _edgeAnim.Tick += delegate { EdgeAnimTick(); };
            }
            _edgeAnimating = true;
            _animStartTick = Environment.TickCount;
            _edgeAnim.Start();
        }

        private const int EdgeAnimSteps = 10;  // 10 * 14ms ≈ 140ms

        private void EdgeAnimTick()
        {
            try
            {
                _animTick++;
                double t = _animTick / (double)EdgeAnimSteps;
                if (t > 1.0) t = 1.0;
                double e = 1.0 - Math.Pow(1.0 - t, 3);   // 先快后慢
                Rectangle r = new Rectangle(
                    (int)Math.Round(_animFrom.X + (_animTo.X - _animFrom.X) * e),
                    (int)Math.Round(_animFrom.Y + (_animTo.Y - _animFrom.Y) * e),
                    (int)Math.Round(_animFrom.Width + (_animTo.Width - _animFrom.Width) * e),
                    (int)Math.Round(_animFrom.Height + (_animTo.Height - _animFrom.Height) * e));
                if (r.Width < 1) r.Width = 1;
                if (r.Height < 1) r.Height = 1;
                Bounds = r;
                if (t >= 1.0)
                {
                    _edgeAnim.Stop();
                    _edgeAnimating = false;
                    Bounds = _animTo;
                    FinishEdgeAnim();
                }
            }
            catch
            {
                try { _edgeAnim.Stop(); } catch { }
                _edgeAnimating = false;
                FinishEdgeAnim();
            }
        }

        private void FinishEdgeAnim()
        {
            try
            {
                if (!_animExpand)
                {
                    // 收好了：只剩一条纯黑细线
                    BackColor = Color.Black;
                    try { TopMost = true; } catch { }
                    Invalidate();
                    try { Update(); } catch { }
                    ScheduleTrim();
                }
                else
                {
                    // 展开了：把界面放回来（万一某一步抛异常，也必须保证控件重新可见）
                    BackColor = Theme.Bg;
                    if (_stripHidden != null)
                    {
                        foreach (Control c in _stripHidden) c.Visible = true;
                        _stripHidden = null;
                    }
                    MinimumSize = new Size(S(340), S(300));
                    try { PerformLayout(); } catch { }
                    try { LayoutHeader(); } catch { }
                    try { TopMost = false; } catch { }
                    try
                    {
                        int round = 2;   // 展开后恢复系统圆角
                        DwmSetWindowAttribute(Handle, 33, ref round, 4);
                    }
                    catch { }
                    try { ApplyRoundRegion(); } catch { }
                    Invalidate();
                }
            }
            catch
            {
                // 兜底：绝不能把界面留在"全黑 + 控件藏起来"的状态
                try
                {
                    BackColor = Theme.Bg;
                    if (_stripHidden != null)
                    {
                        foreach (Control c in _stripHidden) c.Visible = true;
                        _stripHidden = null;
                    }
                    MinimumSize = new Size(S(340), S(300));
                    Invalidate();
                }
                catch { }
            }
        }

        private void ExpandFromEdge()
        {
            try
            {
                if (!_edgeHidden || _edgeAnimating) return;
                _edgeHidden = false;
                _edgeArmed = true;
                _edgeLeaveTick = 0;
                _edgeSuppress = true;
                Rectangle r = _edgeOpenBounds;
                if (r.Width < S(200) || r.Height < S(200))
                {
                    Rectangle wa = Screen.FromControl(this).WorkingArea;
                    r = new Rectangle(wa.Left, wa.Top + S(80), Math.Min(S(600), wa.Width), Math.Min(S(680), wa.Height));
                }
                Rectangle wa2 = Screen.FromControl(this).WorkingArea;
                if (_edgeSide == -1) r.X = wa2.Left;
                else if (_edgeSide == 1) r.X = wa2.Right - r.Width;
                else if (_edgeSide == -2) r.Y = wa2.Top;
                else r.Y = wa2.Bottom - r.Height;

                // 动画期间不受最小尺寸限制，界面先藏着，展开到位再放出来
                MinimumSize = Size.Empty;
                BackColor = Theme.Bg;
                AnimateEdgeTo(r, true);
            }
            catch { _edgeHidden = false; }
            finally { _edgeSuppress = false; }
        }

        private bool IsRememberPos()
        {
            string p = _cfg.StartPos;
            return string.Equals((p ?? "").Trim(), "remember", StringComparison.OrdinalIgnoreCase);
        }

        protected override void OnLoad(EventArgs e)
        {
            base.OnLoad(e);

            // 无边框窗口最大化时不要盖住任务栏
            try { MaximizedBounds = Screen.FromControl(this).WorkingArea; }
            catch { }

            SyncMaximizedState();

            // 保险：万一被系统按最小化启动，先拉回来再定位，否则位置会跑到屏幕中间
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;

            ApplyInitialPlacement();

            // 系统页排第一时，开机直接落在系统页
            if (_cfg.SysFirst && _page != 1) SwitchPage(1);

            // 托盘图标 + 开机启动同步 + 贴边收起
            SetupTray();
            ShowInTaskbar = !(_cfg.TrayIcon && _tray != null);
            try
            {
                // 配置里开着但注册表没写（比如程序挪了位置），补上；关着就不去动注册表
                if (_cfg.AutoStart && !AutoStartEnabled()) SetAutoStart(true);
            }
            catch { }
            ApplyEdgeHideMode();

            // 开机启动（--silent）：按配置的启动位置贴到对应那条边，开着贴边收起就收成一条细线，否则躲进托盘
            if (StartSilent)
            {
                StartSilent = false;
                if (_cfg.EdgeHide)
                {
                    try
                    {
                        Rectangle b = Bounds;
                        if (b.Width < S(200) || b.Height < S(200))
                        {
                            Rectangle wa0 = Screen.PrimaryScreen.WorkingArea;
                            b = new Rectangle(wa0.Left + (wa0.Width - S(600)) / 2, wa0.Top + S(120),
                                              Math.Min(S(600), wa0.Width), Math.Min(S(680), wa0.Height));
                        }
                        Rectangle wa = Screen.FromRectangle(b).WorkingArea;
                        string sp = (_cfg.StartPos ?? "").Trim().ToLowerInvariant();
                        int left = b.Left, top = b.Top;

                        // 顶部类顶到上边、底部类贴到底边；居中/记住位置等就挑最近的一条边
                        if (sp == "top" || sp == "topleft" || sp == "topright") top = wa.Top;
                        else if (sp == "bottom" || sp == "bottomleft" || sp == "bottomright") top = wa.Bottom - b.Height;
                        else
                        {
                            int dTop = b.Top - wa.Top;
                            int dBottom = wa.Bottom - b.Bottom;
                            int dLeft = b.Left - wa.Left;
                            int dRight = wa.Right - b.Right;
                            int d = Math.Min(Math.Min(dTop, dBottom), Math.Min(dLeft, dRight));
                            if (d == dTop) top = wa.Top;
                            else if (d == dBottom) top = wa.Bottom - b.Height;
                            else if (d == dLeft) left = wa.Left;
                            else left = wa.Right - b.Width;
                        }

                        // 先贴到对应边，避免弹出后再“跳”一下
                        Bounds = new Rectangle(left, top, b.Width, b.Height);
                        BeginInvoke((MethodInvoker)delegate
                        {
                            try { CollapseToEdge(); } catch { }
                        });
                    }
                    catch { }
                }
                else if (_cfg.TrayIcon)
                {
                    Hide();
                }
            }
        }

        private void SyncMaximizedState()
        {
            if (_titleBar == null) return;
            bool max = (WindowState == FormWindowState.Maximized);
            if (_titleBar.IsMaximized != max)
            {
                _titleBar.IsMaximized = max;
                _titleBar.Invalidate();
            }
            // 注意：不要在这里改 Padding，最大化/还原时改内边距会让还原位置漂移
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            SyncMaximizedState();
            // 拖边缩放时先不裁圆角，松手后一次性补上，避免每一帧重建 Region 导致闪烁
            if (_rzMode == RZ_NONE) ApplyRoundRegion();
        }

        // ---------- 无边框窗口自己拖边缩放 ----------
        private const int RZ_NONE = 0, RZ_L = 1, RZ_R = 2, RZ_B = 3, RZ_BL = 4, RZ_BR = 5,
                          RZ_T = 6, RZ_TL = 7, RZ_TR = 8;

        private int HitResize(Point p)
        {
            int g = S(7);
            bool l = p.X <= g;
            bool r = p.X >= ClientSize.Width - g;
            bool t = p.Y <= g;
            bool b = p.Y >= ClientSize.Height - g;

            if (t && l) return RZ_TL;
            if (t && r) return RZ_TR;
            if (l && b) return RZ_BL;
            if (r && b) return RZ_BR;
            if (t) return RZ_T;
            if (l) return RZ_L;
            if (r) return RZ_R;
            if (b) return RZ_B;
            return RZ_NONE;
        }

        private void OnFormMouseDown(object sender, MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) return;
            int m = HitResize(e.Location);
            if (m == RZ_NONE) return;

            _rzMode = m;
            _rzStartCursor = Cursor.Position;
            _rzStartBounds = Bounds;
            Capture = true;
            // 拖动期间：取消圆角（系统裁剪 + 自绘 Region 都关掉），松手再补回来。
            // 否则窗口宽度一变，DWM 和 Region 都在重算遮罩，右上角会闪黑边。
            try { int noRound = 1; DwmSetWindowAttribute(Handle, 33, ref noRound, 4); } catch { }
            if (Region != null) { Region old = Region; Region = null; old.Dispose(); }
        }

        private void OnFormMouseMove(object sender, MouseEventArgs e)
        {
            if (_rzMode != RZ_NONE)
            {
                Point cur = Cursor.Position;
                int dx = cur.X - _rzStartCursor.X;
                int dy = cur.Y - _rzStartCursor.Y;

                int nx = _rzStartBounds.X, ny = _rzStartBounds.Y;
                int nw = _rzStartBounds.Width, nh = _rzStartBounds.Height;

                if (_rzMode == RZ_L || _rzMode == RZ_BL || _rzMode == RZ_TL) { nw -= dx; nx += dx; }
                if (_rzMode == RZ_R || _rzMode == RZ_BR || _rzMode == RZ_TR) { nw += dx; }
                if (_rzMode == RZ_B || _rzMode == RZ_BL || _rzMode == RZ_BR) { nh += dy; }
                if (_rzMode == RZ_T || _rzMode == RZ_TL || _rzMode == RZ_TR) { nh -= dy; ny += dy; }

                // 不让窗口被拉出屏幕
                Rectangle wa = Screen.FromPoint(cur).WorkingArea;
                if (nx < wa.Left) { nw -= (wa.Left - nx); nx = wa.Left; }
                if (ny < wa.Top) { nh -= (wa.Top - ny); ny = wa.Top; }
                if (nx + nw > wa.Right) nw = wa.Right - nx;
                if (ny + nh > wa.Bottom) nh = wa.Bottom - ny;

                int minW = Math.Max(S(340), MinimumSize.Width);
                int minH = Math.Max(S(300), MinimumSize.Height);
                if (nw < minW) { if (_rzMode == RZ_L || _rzMode == RZ_BL || _rzMode == RZ_TL) nx = _rzStartBounds.Right - minW; nw = minW; }
                if (nh < minH) { if (_rzMode == RZ_T || _rzMode == RZ_TL || _rzMode == RZ_TR) ny = _rzStartBounds.Bottom - minH; nh = minH; }

                Bounds = new Rectangle(nx, ny, nw, nh);
                return;
            }

            int hit = HitResize(e.Location);
            if (hit == RZ_L || hit == RZ_R) Cursor = Cursors.SizeWE;
            else if (hit == RZ_T || hit == RZ_B) Cursor = Cursors.SizeNS;
            else if (hit == RZ_BL || hit == RZ_TR) Cursor = Cursors.SizeNESW;
            else if (hit == RZ_BR || hit == RZ_TL) Cursor = Cursors.SizeNWSE;
            else Cursor = Cursors.Default;
        }

        private void OnFormMouseUp(object sender, MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) return;
            if (_rzMode != RZ_NONE)
            {
                _rzMode = RZ_NONE;
                Capture = false;
                ApplyRoundCorner();
                SaveBoundsOnly();
            }
        }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams cp = base.CreateParams;
                // 无边框窗口也要让系统认"可最小化"，否则点任务栏图标不会收起
                cp.Style |= 0x00020000;      // WS_MINIMIZEBOX
                cp.Style |= 0x00080000;      // WS_SYSMENU
                cp.ClassStyle |= 0x00020000; // CS_DROPSHADOW：无边框也保留投影
                // 整窗离屏合成：缩放/拖动时不会出现「重绘没跟上」的黑条
                cp.ExStyle |= 0x02000000;    // WS_EX_COMPOSITED
                return cp;
            }
        }

        private void ApplyInitialPlacement()
        {
            try
            {
                if (!IsRememberPos())
                {
                    ApplyStartPos();
                    return;
                }

                if (_cfg.Bounds.IsEmpty || _cfg.Bounds.Width < S(400) || _cfg.Bounds.Height < S(300)) return;

                bool onScreen = false;
                foreach (Screen sc in Screen.AllScreens)
                    if (sc.WorkingArea.IntersectsWith(_cfg.Bounds)) onScreen = true;
                if (!onScreen) return;

                StartPosition = FormStartPosition.Manual;
                Bounds = ClampToWork(_cfg.Bounds);
            }
            catch { }
        }

        // 把矩形限制在它所在屏幕的工作区内
        private Rectangle ClampToWork(Rectangle b)
        {
            Screen sc = Screen.FromRectangle(b);
            Rectangle wa = sc.WorkingArea;

            int w = Math.Min(b.Width, wa.Width);
            int h = Math.Min(b.Height, wa.Height);
            int x = b.X;
            int y = b.Y;

            if (x > wa.Right - w) x = wa.Right - w;
            if (x < wa.Left) x = wa.Left;
            if (y > wa.Bottom - h) y = wa.Bottom - h;
            if (y < wa.Top) y = wa.Top;

            return new Rectangle(x, y, w, h);
        }

        // 按配置把窗口对齐到指定位置
        private void ApplyStartPos()
        {
            // 从贴边细条状态直接改位置会留下"全黑大窗口"，先把界面恢复出来
            LeaveStripState();
            string p = (_cfg.StartPos ?? "").Trim().ToLowerInvariant();
            if (p.Length == 0) p = "bottom";   // 没配置过就默认屏幕底部
            Rectangle wa = Screen.PrimaryScreen.WorkingArea;

            int w, h;
            if (!_cfg.Bounds.IsEmpty && _cfg.Bounds.Width > S(400) && _cfg.Bounds.Height > S(300))
            {
                w = _cfg.Bounds.Width;
                h = _cfg.Bounds.Height;
            }
            else
            {
                w = Width;
                h = Height;
            }
            if (w > wa.Width) w = wa.Width;
            if (h > wa.Height) h = wa.Height;

            int x = wa.Left;
            int y = wa.Top;
            switch (p)
            {
                case "top":
                    x = wa.Left + (wa.Width - w) / 2; y = wa.Top; break;
                case "bottom":
                    x = wa.Left + (wa.Width - w) / 2; y = wa.Bottom - h; break;
                case "topleft":
                    x = wa.Left; y = wa.Top; break;
                case "bottomleft":
                    x = wa.Left; y = wa.Bottom - h; break;
                case "topright":
                    x = wa.Right - w; y = wa.Top; break;
                case "bottomright":
                    x = wa.Right - w; y = wa.Bottom - h; break;
                case "center":
                    x = wa.Left + (wa.Width - w) / 2;
                    y = wa.Top + (wa.Height - h) / 2; break;
                default:
                    // 未知值当成记住上次位置
                    if (!_cfg.Bounds.IsEmpty) { x = _cfg.Bounds.X; y = _cfg.Bounds.Y; }
                    break;
            }

            if (y < wa.Top) y = wa.Top;
            if (x < wa.Left) x = wa.Left;

            StartPosition = FormStartPosition.Manual;
            Bounds = ClampToWork(new Rectangle(x, y, w, h));
        }

        // 从「贴边一条细线」的状态直接恢复成正常面板（不做动画）。
        // 改启动位置、改大小之类要先走这一步，否则会留下整块黑窗口。
        private void LeaveStripState()
        {
            try
            {
                if (_edgeAnim != null) { try { _edgeAnim.Stop(); } catch { } }
                _edgeAnimating = false;
                if (!_edgeHidden && _stripHidden == null) return;
                _edgeHidden = false;
                BackColor = Theme.Bg;
                if (_stripHidden != null)
                {
                    foreach (Control c in _stripHidden) c.Visible = true;
                    _stripHidden = null;
                }
                MinimumSize = new Size(S(340), S(300));
                try { TopMost = false; } catch { }
                try
                {
                    int round = 2;
                    DwmSetWindowAttribute(Handle, 33, ref round, 4);
                }
                catch { }
                try { PerformLayout(); LayoutHeader(); } catch { }
                Invalidate();
            }
            catch { }
        }

        private void LayoutHeader()
        {
            if (_header == null || _searchBox == null) return;
            int pad = S(18);
            int btn = S(34);
            int gap = S(6);
            int top = (_header.Height - btn) / 2;
            int right = _header.ClientSize.Width - pad;

            _btnMore.Location = new Point(right - btn, top);
            right -= btn + gap;
            _btnFolder.Location = new Point(right - btn, top);
            right -= btn + gap;
            _btnRefresh.Location = new Point(right - btn, top);
            right -= btn + gap;

            // 视图按钮：两页都在刷新按钮左边（推荐/网格/列表都走这里）
            if (_viewBtn != null)
            {
                _viewBtn.Visible = true;
                _viewBtn.Location = new Point(right - _viewBtn.Width, top + (btn - _viewBtn.Height) / 2);
                right -= _viewBtn.Width + gap;
            }

            // 搜索：收起时按钮占位，展开时搜索框顶上去、按钮隐藏
            if (_searchBtn != null)
            {
                _searchBtn.Visible = !_searchOpen;
                if (_searchBtn.Visible)
                {
                    _searchBtn.Location = new Point(right - btn, top);
                    right -= btn + gap;
                }
            }

            _searchBox.Visible = _searchOpen;
            if (_searchOpen)
            {
                int sw = right - pad;
                if (sw < S(120)) sw = S(120);
                _searchBox.SetBounds(pad, (_header.Height - S(36)) / 2, sw, S(36));
            }
        }

        // ---------- 搜索栏展开 / 收起 ----------
        private void OpenSearch()
        {
            if (_searchOpen) return;
            _searchOpen = true;
            LayoutHeader();
            _searchBox.Visible = true;
            _searchBox.BringToFront();
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
            Activate();
            _search.Focus();
            _searchBox.Box.Focus();
            _searchBox.Box.SelectAll();
        }

        private void CloseSearch()
        {
            if (!_searchOpen) return;
            _searchOpen = false;
            _suppressSearch = true;
            _search.Text = PhText;
            _search.ForeColor = Theme.SubText;
            _suppressSearch = false;
            _searchBox.SetClearVisible(false);
            ActiveControl = null;
            LayoutHeader();
            Render();
        }

        private void HeaderPaint(object sender, PaintEventArgs e)
        {
            using (Pen p = new Pen(Theme.Line))
                e.Graphics.DrawLine(p, 0, _header.Height - 1, _header.Width, _header.Height - 1);
        }

        // ---------- 数据 ----------
        private string GetQuery()
        {
            if (_search == null) return "";
            string t = _search.Text.Trim();
            if (t == PhText) return "";
            return t;
        }

        // ---------- 页面切换 ----------
        private void SwitchPage(int page)
        {
            if (page == _page) return;
            _page = page;
            _titleBar.Page = page;
            CancelDrag();
            ClearSelection();
            _scrollY = 0;
            LayoutHeader();
            UpdateViewLabel();
            Rebuild();
        }

        // ---------- 视图（两页共用一套，各自记自己的设置） ----------
        private static string ViewName(string v)
        {
            switch (v)
            {
                case "group": return "类别";
                case "grid": return "网格";
                case "list": return "列表";
                default: return "字母";
            }
        }

        // 当前页在用的视图，缺省：系统页列表、我的页类别
        private string CurView
        {
            get
            {
                if (_page == 1) return _cfg.SysView ?? "list";
                return _cfg.MyView ?? "group";
            }
        }

        private void SetCurView(string key)
        {
            if (_page == 1) _cfg.SysView = key; else _cfg.MyView = key;
        }

        private void UpdateViewLabel()
        {
            if (_viewBtn != null) _viewBtn.SetLabel(ViewName(CurView));
        }

        private ToolStripMenuItem SysViewItem(string label, string key)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = string.Equals(CurView, key, StringComparison.OrdinalIgnoreCase);
            it.Click += delegate
            {
                if (string.Equals(CurView, key, StringComparison.OrdinalIgnoreCase)) return;
                SetCurView(key);
                _cfg.Save(_cfgPath);
                UpdateViewLabel();
                Render();
            };
            return it;
        }

        private void ShowViewMenu()
        {
            ContextMenuStrip cm = NewMenu();
            if (_page == 1)
            {
                cm.Items.Add(SysViewItem("字母（同开始菜单）", "letter"));
                cm.Items.Add(SysViewItem("类别", "group"));
            }
            else
            {
                cm.Items.Add(SysViewItem("类别", "group"));
                cm.Items.Add(SysViewItem("字母", "letter"));
            }
            cm.Items.Add(SysViewItem("网格", "grid"));
            cm.Items.Add(SysViewItem("列表", "list"));
            FinishMenu(cm);
            cm.Show(_viewBtn, new Point(0, _viewBtn.Height + 4));
        }

        private void LoadEntries()
        {
            if (_page == 1) { LoadSystemEntries(); return; }

            _all.Clear();
            try { if (!Directory.Exists(_appsDir)) Directory.CreateDirectory(_appsDir); }
            catch { }

            List<string> files = new List<string>();
            try { files.AddRange(Directory.GetFiles(_appsDir)); }
            catch { }
            files.Sort(StringComparer.OrdinalIgnoreCase);

            foreach (string f in files)
            {
                string ext = Path.GetExtension(f).ToLowerInvariant();
                if (ext != ".lnk" && ext != ".url" && ext != ".exe" && ext != ".bat" && ext != ".cmd")
                    continue;

                string fn = Path.GetFileName(f);
                if (_cfg.Hidden.Contains(fn)) continue;

                AppEntry en = new AppEntry();
                en.FilePath = f;
                en.FileName = fn;
                string dn;
                if (_cfg.Names.TryGetValue(fn, out dn) && dn != null && dn.Length > 0) en.DisplayName = dn;
                else en.DisplayName = Path.GetFileNameWithoutExtension(f);

                string g;
                if (!_cfg.ItemGroup.TryGetValue(fn, out g) || g == null || g.Length == 0)
                    g = GroupGuess.Guess(fn);
                en.Group = g;

                en.Broken = false;   // 破损检查放到后台做，别拖慢启动
                _all.Add(en);
            }

            ApplySort();
        }

        // ---------- 系统页面：读开始菜单里的全部应用 ----------
        private void LoadSystemEntries()
        {
            _all.Clear();
            if (_sysCache == null)
            {
                List<AppEntry> list = ScanStartMenu();

                // 再补上商店应用（它们不出现在开始菜单目录里，只能从 AppsFolder 枚举）
                HashSet<string> names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (AppEntry en in list) names.Add(en.DisplayName);
                foreach (AppEntry en in ScanAppsFolder())
                {
                    if (names.Contains(en.DisplayName)) continue;
                    names.Add(en.DisplayName);
                    list.Add(en);
                }

                list.Sort(delegate(AppEntry a, AppEntry b)
                {
                    int r = string.Compare(a.DisplayName, b.DisplayName, StringComparison.CurrentCultureIgnoreCase);
                    if (r == 0) r = string.Compare(a.FileName, b.FileName, StringComparison.OrdinalIgnoreCase);
                    return r;
                });
                _sysCache = list;
            }

            foreach (AppEntry en in _sysCache)
            {
                string g;
                if (!_cfg.SysGroup.TryGetValue(en.FileName, out g) || g == null || g.Length == 0)
                    g = GroupGuess.Guess(en.DisplayName + " " + en.FileName);
                en.Group = g;
                _all.Add(en);
            }
        }

        // 枚举 shell:AppsFolder：和开始菜单「所有应用」同一份清单，含 UWP
        private static List<AppEntry> ScanAppsFolder()
        {
            List<AppEntry> list = new List<AppEntry>();
            object shellApp = null, ns = null, items = null;
            try
            {
                Type t = Type.GetTypeFromProgID("Shell.Application");
                if (t == null) return list;
                shellApp = Activator.CreateInstance(t);
                ns = t.InvokeMember("NameSpace", BindingFlags.InvokeMethod, null, shellApp,
                    new object[] { "shell:AppsFolder" });
                if (ns == null) return list;

                items = ns.GetType().InvokeMember("Items", BindingFlags.InvokeMethod, null, ns, null);
                if (items == null) return list;

                Type ti = items.GetType();
                int n = (int)ti.InvokeMember("Count", BindingFlags.GetProperty, null, items, null);

                for (int i = 0; i < n; i++)
                {
                    try
                    {
                        object it = ti.InvokeMember("Item", BindingFlags.InvokeMethod, null, items, new object[] { i });
                        if (it == null) continue;

                        Type tt = it.GetType();
                        string name = tt.InvokeMember("Name", BindingFlags.GetProperty, null, it, null) as string;
                        string path = tt.InvokeMember("Path", BindingFlags.GetProperty, null, it, null) as string;
                        if (string.IsNullOrEmpty(name) || string.IsNullOrEmpty(path)) continue;
                        if (name.Trim().Length == 0) continue;

                        // 只要 AUMID 形式的条目；带盘符的是传统程序，前面那轮已经拿到了
                        if (path.IndexOf(":\\", StringComparison.Ordinal) >= 0) continue;
                        if (path.IndexOf('!') < 0) continue;

                        AppEntry en = new AppEntry();
                        en.Aumid = path;
                        en.FilePath = "shell:AppsFolder\\" + path;
                        en.FileName = path;
                        en.DisplayName = name.Trim();
                        en.Group = "";
                        en.SystemApp = true;
                        list.Add(en);
                    }
                    catch { }
                }
            }
            catch { }
            finally
            {
                if (items != null) { try { Marshal.ReleaseComObject(items); } catch { } }
                if (ns != null) { try { Marshal.ReleaseComObject(ns); } catch { } }
                if (shellApp != null) { try { Marshal.ReleaseComObject(shellApp); } catch { } }
            }
            return list;
        }

        private static void WalkShortcuts(string dir, List<string> files)
        {
            try
            {
                foreach (string f in Directory.GetFiles(dir))
                {
                    string ext = Path.GetExtension(f).ToLowerInvariant();
                    if (ext == ".lnk" || ext == ".url" || ext == ".appref-ms") files.Add(f);
                }
            }
            catch { }

            try
            {
                foreach (string d in Directory.GetDirectories(dir))
                {
                    string name = Path.GetFileName(d).ToLowerInvariant();
                    // 启动项不是用户要点的应用
                    if (name == "startup" || name == "启动") continue;
                    WalkShortcuts(d, files);
                }
            }
            catch { }
        }

        private static List<AppEntry> ScanStartMenu()
        {
            List<string> roots = new List<string>();
            try { roots.Add(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.StartMenu), "Programs")); }
            catch { }
            try { roots.Add(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonStartMenu), "Programs")); }
            catch { }

            List<AppEntry> list = new List<AppEntry>();
            HashSet<string> seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

            foreach (string root in roots)
            {
                if (!Directory.Exists(root)) continue;
                List<string> files = new List<string>();
                WalkShortcuts(root, files);
                files.Sort(StringComparer.OrdinalIgnoreCase);

                foreach (string f in files)
                {
                    string name = Path.GetFileNameWithoutExtension(f).Trim();
                    if (name.Length == 0) continue;
                    // 卸载程序不属于「打开某个软件」
                    if (name.IndexOf("卸载", StringComparison.OrdinalIgnoreCase) >= 0) continue;
                    if (!seen.Add(name)) continue;

                    AppEntry en = new AppEntry();
                    en.FilePath = f;
                    en.FileName = Path.GetFileName(f);
                    en.DisplayName = name;
                    en.Group = "";
                    en.SystemApp = true;
                    list.Add(en);
                }
            }

            list.Sort(delegate(AppEntry a, AppEntry b)
            {
                int r = string.Compare(a.DisplayName, b.DisplayName, StringComparison.CurrentCultureIgnoreCase);
                if (r == 0) r = string.Compare(a.FileName, b.FileName, StringComparison.OrdinalIgnoreCase);
                return r;
            });
            return list;
        }

        // 名称比较：用系统区域设置，中文按拼音、英文按字母，跟资源管理器一致
        private static int CompareName(string a, string b)
        {
            int r = string.Compare(a ?? "", b ?? "", StringComparison.CurrentCultureIgnoreCase);
            if (r != 0) return r;
            return string.Compare(a ?? "", b ?? "", StringComparison.Ordinal);
        }

        private void ApplySort()
        {
            switch (_cfg.Sort)
            {
                case "name_desc":
                    _all.Sort(delegate(AppEntry a, AppEntry b)
                    {
                        int r = CompareName(a.DisplayName, b.DisplayName);
                        if (r == 0) r = CompareName(a.FileName, b.FileName);
                        return -r;
                    });
                    return;

                case "name":
                    _all.Sort(delegate(AppEntry a, AppEntry b)
                    {
                        int r = CompareName(a.DisplayName, b.DisplayName);
                        if (r == 0) r = CompareName(a.FileName, b.FileName);
                        return r;
                    });
                    return;

                case "type":
                    _all.Sort(delegate(AppEntry a, AppEntry b)
                    {
                        int r = string.Compare(Path.GetExtension(a.FileName), Path.GetExtension(b.FileName),
                                               StringComparison.OrdinalIgnoreCase);
                        if (r == 0) r = CompareName(a.DisplayName, b.DisplayName);
                        return r;
                    });
                    return;

                default:
                    ApplyOrder();
                    return;
            }
        }

        private void ApplyOrder()
        {
            if (_cfg.Order.Count == 0) return;

            Dictionary<string, int> pos = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            for (int i = 0; i < _cfg.Order.Count; i++)
            {
                if (!pos.ContainsKey(_cfg.Order[i])) pos[_cfg.Order[i]] = i;
            }

            _all.Sort(delegate(AppEntry a, AppEntry b)
            {
                int pa, pb;
                bool ha = pos.TryGetValue(a.FileName, out pa);
                bool hb = pos.TryGetValue(b.FileName, out pb);
                if (ha && hb) return pa.CompareTo(pb);
                if (ha) return -1;
                if (hb) return 1;
                return string.Compare(a.FileName, b.FileName, StringComparison.OrdinalIgnoreCase);
            });
        }

        private static bool IsBroken(string path)
        {
            string ext = Path.GetExtension(path).ToLowerInvariant();
            if (ext != ".lnk") return !File.Exists(path);

            try
            {
                Type t = Type.GetTypeFromProgID("WScript.Shell");
                if (t == null) return false;
                object sh = Activator.CreateInstance(t);
                object sc = t.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, sh, new object[] { path });
                object targetObj = t.InvokeMember("TargetPath", BindingFlags.GetProperty, null, sc, null);
                string target = targetObj as string;
                if (target == null || target.Length == 0) return false;
                if (target.IndexOf('%') >= 0) target = Environment.ExpandEnvironmentVariables(target);
                if (File.Exists(target) || Directory.Exists(target)) return false;
                return true;
            }
            catch { return false; }
        }

        private int IconPx()
        {
            if (_cfg.IconSize <= 32) return 64;
            if (_cfg.IconSize >= 64) return 256;
            return 96;
        }

        private static bool IsBrokenFast(string path, Type t, object sh)
        {
            string ext = Path.GetExtension(path).ToLowerInvariant();
            if (ext != ".lnk") return !File.Exists(path);

            try
            {
                if (t == null || sh == null) return false;
                object sc = t.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, sh, new object[] { path });
                object targetObj = t.InvokeMember("TargetPath", BindingFlags.GetProperty, null, sc, null);
                string target = targetObj as string;
                if (target == null || target.Length == 0) return false;
                if (target.IndexOf('%') >= 0) target = Environment.ExpandEnvironmentVariables(target);
                if (File.Exists(target) || Directory.Exists(target)) return false;
                return true;
            }
            catch { return false; }
        }

        private Bitmap GetIcon(string path)
        {
            Bitmap b;
            if (_iconCache.TryGetValue(path, out b) && b != null) return b;

            int px = IconPx();
            _iconKeys[path] = IconStore.MakeKey(path, px);

            // 先摆占位图，真图标（含 icons.dat 里的缓存）一律交给后台线程解，界面不被拖住
            b = IconHelper.Placeholder(px);
            _iconCache[path] = b;
            QueueIcon(path, px);
            return b;
        }

        private static Bitmap DecodePng(byte[] png)
        {
            try
            {
                using (MemoryStream ms = new MemoryStream(png))
                using (Bitmap src = new Bitmap(ms))
                {
                    return new Bitmap(src);
                }
            }
            catch { return null; }
        }

        private static byte[] EncodePng(Bitmap bmp)
        {
            try
            {
                using (MemoryStream ms = new MemoryStream())
                {
                    bmp.Save(ms, System.Drawing.Imaging.ImageFormat.Png);
                    return ms.ToArray();
                }
            }
            catch { return null; }
        }

        private void QueueIcon(string path, int px)
        {
            lock (_bgLock)
            {
                if (_bgQueued.Contains(path)) return;
                _bgQueued.Add(path);
                _iconJobs.Enqueue(new IconJob(path, px));

                // 按积压量补线程：串行取 30 个图标要一两秒，3 路并行差不多降到三分之一
                int want = Math.Min(MaxIconWorkers, _iconJobs.Count);
                while (_workerCount < want)
                {
                    _workerCount++;
                    System.Threading.Thread t = new System.Threading.Thread(IconWorkerLoop);
                    t.IsBackground = true;
                    t.SetApartmentState(System.Threading.ApartmentState.STA);
                    t.Start();
                }
                System.Threading.Monitor.PulseAll(_bgLock);
            }
        }

        // 取图标的 STA 工作线程：外壳接口在 STA 上最稳，同时开几路并行缩短总时间
        private void IconWorkerLoop()
        {
            while (true)
            {
                IconJob job;
                lock (_bgLock)
                {
                    while (_iconJobs.Count == 0) System.Threading.Monitor.Wait(_bgLock);
                    job = _iconJobs.Dequeue();
                }
                LoadIconWorker(job.Path, job.Px);
            }
        }

        private void LoadIconWorker(string path, int px)
        {
            Bitmap bmp = null;
            byte[] cached = null;
            string key = IconStore.MakeKey(path, px);
            lock (_bgLock)
            {
                byte[] tmp;
                if (_iconStore.TryGetValue(key, out tmp)) cached = tmp;
            }

            // icons.dat 里已经有上次的图标，直接解 PNG 就行，不用再问系统
            if (cached != null && cached.Length > 0) bmp = DecodePng(cached);

            if (bmp == null)
            {
                try
                {
                    if (path.StartsWith("shell:AppsFolder\\", StringComparison.OrdinalIgnoreCase) && path.IndexOf('!') > 0)
                    {
                        // 商店应用：直接去包目录里挑 logo
                        string aumid = path.Substring("shell:AppsFolder\\".Length);
                        bmp = IconHelper.GetUwpIcon(aumid, px);
                    }
                    if (bmp == null) bmp = IconHelper.GetReal(path, px);
                }
                catch { }
            }

            Bitmap forUi = null;
            if (bmp != null) { try { forUi = new Bitmap(bmp); } catch { } }

            // 顺手压成 PNG，攒够一批就落盘到 icons.dat（下次启动直接用）
            byte[] png = null;
            if (forUi != null && px >= 32) png = EncodePng(forUi);

            if (bmp != null) { try { bmp.Dispose(); } catch { } }

            lock (_bgLock) { _bgQueued.Remove(path); }
            if (forUi == null) return;

            try
            {
                BeginInvoke(new MethodInvoker(delegate
                {
                    Bitmap old;
                    if (_iconCache.TryGetValue(path, out old) && old != null && old != forUi)
                    {
                        try { old.Dispose(); } catch { }
                    }
                    _iconCache[path] = forUi;

                    IconTile t;
                    if (_tileMap.TryGetValue(path, out t) && t != null && !t.IsDisposed)
                        t.SetIcon(forUi);

                    if (png != null)
                    {
                        _iconKeys[path] = key;
                        lock (_bgLock) { _iconStore[key] = png; }
                        _iconStoreDirty++;
                        if (_iconStoreDirty >= 8) SaveIconStore(false);
                    }
                }));
            }
            catch { }
        }

        // 把图标缓存写回 icons.dat（只留当前还在用的条目）
        private void SaveIconStore(bool sync)
        {
            _iconStoreDirty = 0;
            try
            {
                Dictionary<string, byte[]> snapshot;
                lock (_bgLock) { snapshot = new Dictionary<string, byte[]>(_iconStore, StringComparer.OrdinalIgnoreCase); }
                HashSet<string> live = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                // 两个页面的条目都要留着，不然来回切页会把另一页的图标缓存删掉，下次又得重新取
                foreach (AppEntry e in _all) if (e != null && e.FilePath != null) live.Add(e.FilePath.ToLowerInvariant());
                if (_sysCache != null)
                    foreach (AppEntry e in _sysCache) if (e != null && e.FilePath != null) live.Add(e.FilePath.ToLowerInvariant());
                try
                {
                    foreach (string f in Directory.GetFiles(_appsDir)) live.Add(f.ToLowerInvariant());
                }
                catch { }

                string path = _iconStorePath;
                if (sync)
                {
                    IconStore.Save(path, snapshot, live);
                    return;
                }
                System.Threading.ThreadPool.QueueUserWorkItem(delegate
                {
                    IconStore.Save(path, snapshot, live);
                });
            }
            catch { }
        }

        private void StartBackgroundWork()
        {
            System.Threading.ThreadPool.QueueUserWorkItem(delegate { CheckBrokenWorker(); });

            // 启动 2 秒后就去问 GitHub：查到就只在标题栏右上角点亮提示，不弹窗
            if (_cfg.AutoUpdate)
            {
                System.Windows.Forms.Timer t = new System.Windows.Forms.Timer();
                t.Interval = 2000;
                t.Tick += delegate
                {
                    t.Stop();
                    t.Dispose();
                    CheckForUpdate(true);
                };
                t.Start();
            }
        }

        // 复用同一个 WScript.Shell，逐个确认快捷方式的目标还在不在
        private void CheckBrokenWorker()
        {
            object sh = null;
            Type t = null;
            try
            {
                t = Type.GetTypeFromProgID("WScript.Shell");
                if (t != null) sh = Activator.CreateInstance(t);

                AppEntry[] snapshot = _all.ToArray();
                foreach (AppEntry en in snapshot)
                {
                    if (!IsBrokenFast(en.FilePath, t, sh)) continue;
                    AppEntry target = en;
                    try
                    {
                        BeginInvoke(new MethodInvoker(delegate
                        {
                            target.Broken = true;
                            IconTile tile;
                            if (_tileMap.TryGetValue(target.FilePath, out tile) && tile != null && !tile.IsDisposed)
                                tile.Invalidate();
                        }));
                    }
                    catch { }
                }
            }
            catch { }
            finally
            {
                if (sh != null) { try { Marshal.ReleaseComObject(sh); } catch { } }
            }
        }

        private void ClearIconCache()
        {
            foreach (Bitmap b in _iconCache.Values)
            {
                if (b != null) { try { b.Dispose(); } catch { } }
            }
            _iconCache.Clear();
        }

        // ---------- 渲染 ----------
        private void Render()
        {
            if (_flow == null) return;

            string q = GetQuery();
            List<AppEntry> shown = new List<AppEntry>();
            foreach (AppEntry en in _all)
            {
                if (q.Length == 0)
                {
                    shown.Add(en);
                }
                else if (en.DisplayName.IndexOf(q, StringComparison.OrdinalIgnoreCase) >= 0 ||
                         en.FileName.IndexOf(q, StringComparison.OrdinalIgnoreCase) >= 0)
                {
                    shown.Add(en);
                }
            }

            _canvas.SuspendLayout();
            _tileMap.Clear();
            while (_canvas.Controls.Count > 0)
            {
                Control c = _canvas.Controls[0];
                _canvas.Controls.RemoveAt(0);
                c.Dispose();
            }

            if (_all.Count == 0)
            {
                Label empty = new Label();
                empty.AutoSize = false;
                if (_page == 1)
                    empty.Text = "没有从开始菜单里读到应用\r\n\r\n如果你确认系统里装了程序，可以点右上角的刷新按钮再读一次。";
                else
                    empty.Text = "这里还是空的\r\n\r\n把桌面上的快捷方式（.lnk）拖进这个窗口，\r\n或者直接放进 Apps 文件夹，它们就会出现在这里。";
                empty.ForeColor = Theme.SubText;
                empty.Font = new Font("Microsoft YaHei UI", 10f);
                empty.TextAlign = ContentAlignment.MiddleCenter;
                empty.Size = new Size(_canvas.Width - S(20), S(200));
                empty.Margin = new Padding(0, S(40), 0, 0);
                _canvas.Controls.Add(empty);
            }
            else if (shown.Count == 0)
            {
                Label none = new Label();
                none.AutoSize = false;
                none.Text = "没有找到匹配的快捷方式";
                none.ForeColor = Theme.SubText;
                none.Font = new Font("Microsoft YaHei UI", 10f);
                none.TextAlign = ContentAlignment.MiddleCenter;
                none.Size = new Size(_canvas.Width - S(20), S(160));
                none.Margin = new Padding(0, S(40), 0, 0);
                _canvas.Controls.Add(none);
            }
            else
            {
                int iconPx = S(_cfg.IconSize);
                // 每页有自己的视图；搜索时一律摊平成一条流
                string view = CurView;
                bool letterView = view == "letter" && q.Length == 0;
                bool flatView = view == "grid" || view == "list";
                bool grouped = _cfg.Grouped && q.Length == 0 && !flatView && view == "group";

                if (letterView)
                {
                    List<char> heads = new List<char>();
                    Dictionary<char, List<AppEntry>> bucket = new Dictionary<char, List<AppEntry>>();
                    foreach (AppEntry en in shown)
                    {
                        char k = LetterIndex.Of(en.DisplayName);
                        List<AppEntry> list;
                        if (!bucket.TryGetValue(k, out list))
                        {
                            list = new List<AppEntry>();
                            bucket[k] = list;
                            heads.Add(k);
                        }
                        list.Add(en);
                    }
                    heads.Sort(delegate(char a, char b) { return LetterIndex.Rank(a).CompareTo(LetterIndex.Rank(b)); });

                    foreach (char k in heads)
                    {
                        string g = k.ToString();
                        // 两页都有字母分组，折叠状态分开记，省得互相牵连
                        string ckey = (_page == 1 ? "S:" : "M:") + g;
                        bool collapsed = _cfg.Collapsed.Contains(ckey);
                        GroupHeader head = new GroupHeader(g, bucket[k].Count, collapsed, _scale, true);
                        head.Width = GroupHeaderWidth();
                        head.Margin = new Padding(0, S(6), 0, 0);
                        string gname = ckey;
                        head.Toggle += delegate
                        {
                            if (_cfg.Collapsed.Contains(gname)) _cfg.Collapsed.Remove(gname);
                            else _cfg.Collapsed.Add(gname);
                            _cfg.Save(_cfgPath);
                            Render();
                        };
                        _canvas.Controls.Add(head);

                        if (collapsed) continue;
                        foreach (AppEntry en in bucket[k]) AddTile(en, S(32));
                    }
                }
                else if (!grouped)
                {
                    foreach (AppEntry en in shown) AddTile(en, iconPx);
                }
                else
                {
                    // 按分类分组：先出现分类标题，再排该分类的图标
                    List<string> order = new List<string>(_cfg.Groups);
                    foreach (AppEntry en in shown)
                    {
                        bool has = false;
                        foreach (string g in order)
                            if (string.Equals(g, en.Group, StringComparison.OrdinalIgnoreCase)) { has = true; break; }
                        if (!has && en.Group != null && en.Group.Length > 0) order.Add(en.Group);
                    }

                    foreach (string g in order)
                    {
                        List<AppEntry> items = new List<AppEntry>();
                        foreach (AppEntry en in shown)
                            if (string.Equals(en.Group, g, StringComparison.OrdinalIgnoreCase)) items.Add(en);
                        if (items.Count == 0) continue;

                        bool collapsed = _cfg.Collapsed.Contains(g);
                        GroupHeader head = new GroupHeader(g, items.Count, collapsed, _scale, false);
                        head.Width = GroupHeaderWidth();
                        head.Margin = new Padding(0, S(6), 0, S(2));
                        string gname = g;
                        head.Toggle += delegate
                        {
                            if (_cfg.Collapsed.Contains(gname)) _cfg.Collapsed.Remove(gname);
                            else _cfg.Collapsed.Add(gname);
                            _cfg.Save(_cfgPath);
                            Render();
                        };
                        _canvas.Controls.Add(head);

                        if (collapsed) continue;
                        foreach (AppEntry en in items) AddTile(en, iconPx);
                    }
                }
            }

            _canvas.ResumeLayout(true);
            RelayoutFlow();
            SetScroll(_scrollY);
            ScheduleTrim();
        }

        private int GroupHeaderWidth()
        {
            int w = _canvas.Width - S(18);
            if (w < S(120)) w = S(120);
            return w;
        }

        private void RefreshGroupHeaderWidths()
        {
            RelayoutFlow();
        }

        // 手动排版：组头独占一行，图标按可用宽度折行；坐标相对内层画布
        private bool _laying;
        private int _contentH;
        private int _scrollY;

        private void RelayoutFlow()
        {
            if (_flow == null || _canvas == null || _laying) return;
            _laying = true;
            try
            {
                _canvas.SuspendLayout();

                int avail = _flow.ClientSize.Width - _flow.Padding.Horizontal;
                if (avail < S(80)) avail = S(80);
                if (_canvas.Width != avail) _canvas.Width = avail;

                int x = 0, y = 0, rowH = 0, bottom = 0;

                foreach (Control c in _canvas.Controls)
                {
                    GroupHeader head = c as GroupHeader;
                    if (head != null)
                    {
                        if (x > 0) { y += rowH; x = 0; rowH = 0; }
                        int mt = head.Margin.Top, mb = head.Margin.Bottom;
                        head.SetBounds(0, y + mt, avail, head.Height);
                        y += mt + head.Height + mb;
                        rowH = 0;
                        bottom = y;
                        continue;
                    }

                    int cw = c.Width + c.Margin.Horizontal;
                    int ch = c.Height + c.Margin.Vertical;
                    if (x > 0 && x + cw > avail) { y += rowH; x = 0; rowH = 0; }
                    c.SetBounds(x + c.Margin.Left, y + c.Margin.Top, c.Width, c.Height);
                    x += cw;
                    if (ch > rowH) rowH = ch;
                    if (y + ch > bottom) bottom = y + ch;
                }

                _contentH = bottom + _flow.Padding.Bottom;
                if (_canvas.Height != _contentH) _canvas.Height = _contentH;

                _canvas.ResumeLayout(false);
            }
            finally { _laying = false; }

            UpdateScrollMetrics();
            ApplyScroll();
        }

        private void UpdateScrollMetrics()
        {
            if (_scrollBar == null || _flow == null) return;

            int viewH = _flow.ClientSize.Height - _flow.Padding.Top - _flow.Padding.Bottom;
            if (viewH < 1) viewH = 1;

            _scrollBar.ViewH = viewH;
            _scrollBar.ContentH = _contentH;
            _scrollBar.Max = Math.Max(1, _contentH - viewH);
            if (_scrollY > _scrollBar.Max) _scrollY = _scrollBar.Max;
            if (_scrollY < 0) _scrollY = 0;
            _scrollBar.Value = _scrollY;

            _scrollBar.Bounds = new Rectangle(
                _flow.Right - _scrollBar.Width - S(2),
                _flow.Top + _flow.Padding.Top,
                _scrollBar.Width,
                Math.Max(8, viewH));
            _scrollBar.Visible = _scrollBar.Needed;
            _scrollBar.BringToFront();
        }

        private void ApplyScroll()
        {
            if (_canvas == null) return;
            _canvas.Top = _flow.Padding.Top - _scrollY;
        }

        private void SetScroll(int v)
        {
            int max = _scrollBar == null ? 0 : _scrollBar.Max;
            if (v < 0) v = 0;
            if (v > max) v = max;
            if (v == _scrollY) return;
            _scrollY = v;
            if (_scrollBar != null) { _scrollBar.Value = v; _scrollBar.Invalidate(); }
            ApplyScroll();
        }

        private void ScrollBy(int delta)
        {
            SetScroll(_scrollY + delta);
        }

        private void AddTile(AppEntry en, int iconPx)
        {
            Bitmap icon = GetIcon(en.FilePath);
            IconTile tile = new IconTile(en, icon, iconPx, _scale);

            // 列表视图：一行一个，图标缩小到 28
            string cv = CurView;
            if (cv == "list" && GetQuery().Length == 0)
                tile.UseListMode(Math.Max(S(160), _canvas.Width - S(18)), S(28));
            // 字母视图：密排小磁贴
            else if (cv == "letter" && GetQuery().Length == 0)
                tile.UseCompactMode(S(86), S(86));
            _tileMap[en.FilePath] = tile;
            tile.Launch += delegate(object s, EventArgs e2) { OnTileLaunch((IconTile)s); };
            tile.ContextRequested += delegate(object s, EventArgs e2) { ShowTileMenu((IconTile)s); };
            tile.SelectionRequested += OnTileSelectionRequested;
            tile.MouseDown += OnTileMouseDown;
            tile.MouseMove += OnTileMouseMove;
            tile.MouseUp += OnTileMouseUp;
            _tip.SetToolTip(tile, en.DisplayName + "\r\n" + en.FilePath +
                (en.Broken ? "\r\n（目标已丢失）" : ""));
            _canvas.Controls.Add(tile);
        }

        private void Rebuild()
        {
            LoadEntries();
            Render();
        }

        private void RebuildWithIcons()
        {
            ClearIconCache();
            // 手动刷新时把开始菜单也重扫一遍，新装的软件才会出现
            _sysCache = null;
            LoadEntries();
            Render();
        }

        // ---------- 交互 ----------
        private void OnTileLaunch(IconTile tile)
        {
            // 单击模式下手抖点两下，只认第一次
            int now = Environment.TickCount;
            if (IconTile.SingleClickOpen && _lastLaunchTile == tile && now - _lastLaunchTick < 500) return;
            _lastLaunchTile = tile;
            _lastLaunchTick = now;

            Launch(tile.Entry.FilePath, false);
        }

        private void Launch(string path, bool admin)
        {
            try
            {
                // 商店应用没有可执行文件，交给外壳按 AUMID 激活
                if (path.StartsWith("shell:AppsFolder\\", StringComparison.OrdinalIgnoreCase))
                {
                    ProcessStartInfo uwp = new ProcessStartInfo();
                    uwp.FileName = "explorer.exe";
                    uwp.Arguments = "\"" + path + "\"";
                    uwp.UseShellExecute = true;
                    Process.Start(uwp);

                    if (_cfg != null && _cfg.MinimizeOnLaunch) MinimizeSoon();
                    return;
                }

                ProcessStartInfo psi = new ProcessStartInfo();
                psi.FileName = path;
                psi.UseShellExecute = true;
                psi.WorkingDirectory = Path.GetDirectoryName(path);
                if (admin) psi.Verb = "runas";
                Process.Start(psi);

                // 启动成功后把面板收进任务栏（给系统一点时间把新窗口顶上来）
                if (_cfg != null && _cfg.MinimizeOnLaunch && !admin) MinimizeSoon();
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, "无法启动：\r\n" + path + "\r\n\r\n" + ex.Message,
                    "启动失败", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            }
        }

        private void MinimizeSoon()
        {
            Timer t = new Timer();
            t.Interval = 450;
            t.Tick += delegate
            {
                t.Stop();
                t.Dispose();
                if (IsDisposed) return;

                // 开着贴边收起：直接收成一条细线，不去最小化
                if (_cfg != null && _cfg.EdgeHide && Visible && WindowState == FormWindowState.Normal)
                {
                    try
                    {
                        Rectangle wa = Screen.FromControl(this).WorkingArea;
                        Rectangle b = Bounds;
                        bool atEdge = Left <= wa.Left + S(4) || Right >= wa.Right - S(4)
                                   || Top <= wa.Top + S(4) || Bottom >= wa.Bottom - S(4);
                        // 没贴边就收到底部（和“启动位置=底部”一致）
                        if (!atEdge) Bounds = new Rectangle(b.Left, wa.Bottom - b.Height, b.Width, b.Height);
                        CollapseToEdge();
                        return;
                    }
                    catch { }
                }

                if (WindowState != FormWindowState.Minimized)
                    WindowState = FormWindowState.Minimized;
            };
            t.Start();
        }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            // 正在搜索框里打字时不抢键
            if (!(ActiveControl is TextBox))
            {
                if (keyData == Keys.Delete)
                {
                    // 系统页面只读，Delete 不删东西
                    if (_page == 0)
                    {
                        List<IconTile> sel = SelectedTiles();
                        if (sel.Count > 0) { DeleteEntries(sel); return true; }
                    }
                }
                else if (keyData == (Keys.Control | Keys.A))
                {
                    SelectAllTiles();
                    return true;
                }
                else if (keyData == Keys.Escape)
                {
                    ClearSelection();
                    return true;
                }
            }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        private void ClearSelection()
        {
            foreach (Control c in _canvas.Controls)
            {
                IconTile t = c as IconTile;
                if (t != null) t.Selected = false;
            }
            _selAnchor = null;
        }

        // ---------- 多选 ----------
        private List<IconTile> SelectedTiles()
        {
            List<IconTile> list = new List<IconTile>();
            foreach (Control c in _canvas.Controls)
            {
                IconTile t = c as IconTile;
                if (t != null && t.Selected) list.Add(t);
            }
            return list;
        }

        private void OnTileSelectionRequested(object sender, MouseEventArgs e)
        {
            IconTile tile = sender as IconTile;
            if (tile == null) return;

            bool ctrl = (ModifierKeys & Keys.Control) == Keys.Control;
            bool shift = (ModifierKeys & Keys.Shift) == Keys.Shift;

            // 右键：点到的图标没选中时，就当成单选它；已在选择集里则保留整组
            if (e.Button == MouseButtons.Right)
            {
                if (!tile.Selected)
                {
                    ClearSelection();
                    tile.Selected = true;
                    _selAnchor = tile;
                }
                else if (_selAnchor == null)
                {
                    _selAnchor = tile;
                }
                return;
            }

            if (e.Button != MouseButtons.Left) return;

            if (shift && _selAnchor != null && _selAnchor != tile && _selAnchor.Parent != null)
            {
                // 按画布里的排列顺序取区间（mousedown 时 tile 仍保持原选中状态）
                int a = _canvas.Controls.GetChildIndex(_selAnchor);
                int b = _canvas.Controls.GetChildIndex(tile);
                if (a >= 0 && b >= 0)
                {
                    if (!ctrl) foreach (Control c in _canvas.Controls) { IconTile t = c as IconTile; if (t != null) t.Selected = false; }
                    int lo = Math.Min(a, b), hi = Math.Max(a, b);
                    for (int i = lo; i <= hi; i++)
                    {
                        IconTile t = _canvas.Controls[i] as IconTile;
                        if (t != null) t.Selected = true;
                    }
                    return;
                }
            }

            if (ctrl)
            {
                tile.Selected = !tile.Selected;
                _selAnchor = tile;
                return;
            }

            ClearSelection();
            tile.Selected = true;
            _selAnchor = tile;
        }

        /// 右键菜单里的「选择全部」（分组/搜索过滤时只作用于当前看得见的）
        private void SelectAllTiles()
        {
            foreach (Control c in _canvas.Controls)
            {
                IconTile t = c as IconTile;
                if (t != null) t.Selected = true;
            }
        }

        // ---------- 拖拽排序 ----------
        private void CancelDrag()
        {
            if (_ghost != null)
            {
                try { _ghost.Hide(); _ghost.Close(); _ghost.Dispose(); }
                catch { }
                _ghost = null;
            }
            if (_dropBar != null) _dropBar.Visible = false;

            if (_dragTile != null)
            {
                _dragTile.Dragging = false;
                _dragTile.Capture = false;
                _dragTile.Invalidate();
            }

            _dragArmed = false;
            _dragMoved = false;
            _dragTile = null;
            _dropIndex = -1;
            _dropTargetTile = null;
        }

        private void OnTileMouseDown(object sender, MouseEventArgs e)
        {
            IconTile tile = sender as IconTile;
            if (tile == null || e.Button != MouseButtons.Left) return;

            _pressPoint = Cursor.Position;

            // 系统页面不支持拖拽排序
            if (_page == 1) return;

            // Ctrl / Shift 是多选手势，别顺手武装拖拽排序
            if ((ModifierKeys & (Keys.Control | Keys.Shift)) != 0) return;

            if (GetQuery().Length > 0) return;

            _dragTile = tile;
            _dragArmed = true;
            _dragMoved = false;
            _dragOrigin = Cursor.Position;
            tile.Capture = true;
        }

        private void OnTileMouseMove(object sender, MouseEventArgs e)
        {
            if (!_dragArmed || _dragTile == null) return;

            // 左键已经松开了（启动程序、弹 UAC、切窗口都可能把 MouseUp 吞掉），
            // 这时候不能再让图标跟着鼠标跑
            if ((Control.MouseButtons & MouseButtons.Left) == 0)
            {
                CancelDrag();
                return;
            }

            if (!_dragMoved)
            {
                int dx = Math.Abs(Cursor.Position.X - _dragOrigin.X);
                int dy = Math.Abs(Cursor.Position.Y - _dragOrigin.Y);
                if (dx + dy < S(9)) return;

                _dragMoved = true;
                _dragTile.Dragging = true;
                _dragTile.Invalidate();

                _ghost = new DragGhost(_dragTile.IconImage, _dragTile.IconPx,
                    _dragTile.Entry.DisplayName, _scale);
                _ghost.Show();
            }

            if (_ghost != null && !_ghost.IsDisposed)
            {
                _ghost.Location = new Point(
                    Cursor.Position.X - _ghost.Width / 2,
                    Cursor.Position.Y - _ghost.Height / 2);
            }

            UpdateDropTarget();
        }

        private void UpdateDropTarget()
        {
            if (_canvas.Controls.Count == 0 || _ghost == null || _dropBar == null)
            {
                _dropIndex = -1;
                if (_dropBar != null) _dropBar.Visible = false;
                return;
            }

            Point p = _canvas.PointToClient(Cursor.Position);

            IconTile best = null;
            int bestDist = int.MaxValue;
            int bestIndex = -1;
            bool grouped = _cfg.Grouped && GetQuery().Length == 0;

            for (int i = 0; i < _canvas.Controls.Count; i++)
            {
                IconTile t = _canvas.Controls[i] as IconTile;
                if (t == null || t == _dragTile) continue;

                // 分组时只在本组内换位置，跨组请用右键"归类到"
                if (grouped && !string.Equals(t.Entry.Group, _dragTile.Entry.Group, StringComparison.OrdinalIgnoreCase))
                    continue;

                int cx = t.Left + t.Width / 2;
                int cy = t.Top + t.Height / 2;
                int d = Math.Abs(cx - p.X) + Math.Abs(cy - p.Y);
                if (d < bestDist) { bestDist = d; best = t; bestIndex = i; }
            }

            if (best == null || bestDist > S(240))
            {
                _dropIndex = -1;
                _dropTargetTile = null;
                _dropBar.Visible = false;
                return;
            }

            bool after = p.X > best.Left + best.Width / 2;
            _dropIndex = after ? bestIndex + 1 : bestIndex;
            _dropTargetTile = best;
            _dropAfter = after;

            int flowX = after ? best.Right + S(2) : best.Left - S(5);
            Point screenPt = _canvas.PointToScreen(new Point(flowX, best.Top));
            Point formPt = PointToClient(screenPt);

            _dropBar.SetBounds(formPt.X, formPt.Y, S(3), best.Height);
            _dropBar.Visible = true;
            _dropBar.BringToFront();
        }

        private void OnTileMouseUp(object sender, MouseEventArgs e)
        {
            IconTile tile = sender as IconTile;
            if (tile == null) return;
            if (e.Button != MouseButtons.Left)
            {
                CancelDrag();
                return;
            }

            // 只有"真的拖起来了"才算拖拽；按下就松手就是单击
            bool moved = _dragMoved;

            tile.Capture = false;

            IconTile dragTile = _dragTile;
            IconTile dropTile = _dropTargetTile;
            bool dropAfter = _dropAfter;

            if (_ghost != null)
            {
                try { _ghost.Hide(); _ghost.Close(); _ghost.Dispose(); }
                catch { }
                _ghost = null;
            }
            if (_dropBar != null) _dropBar.Visible = false;

            if (dragTile != null)
            {
                dragTile.Dragging = false;
                dragTile.Invalidate();
            }

            _dragArmed = false;
            _dragMoved = false;
            _dragTile = null;
            _dropIndex = -1;
            _dropTargetTile = null;

            if (moved && dragTile != null && dropTile != null)
            {
                MoveEntryInList(dragTile.Entry, dropTile.Entry, dropAfter);
            }

            // 单击打开：只要没拖起来就算"点了一下"
            bool movedAway = Math.Abs(Cursor.Position.X - _pressPoint.X) + Math.Abs(Cursor.Position.Y - _pressPoint.Y) >= S(9);
            if (IconTile.SingleClickOpen && !moved && !movedAway) tile.RaiseLaunch();
        }

        // 直接在数据里换位置，再整体重绘一次，避免控件索引和分组打架
        private void MoveEntryInList(AppEntry src, AppEntry dst, bool after)
        {
            if (src == null || dst == null || src == dst) return;

            int from = _all.IndexOf(src);
            int to = _all.IndexOf(dst);
            if (from < 0 || to < 0) return;

            if (after) to++;
            if (from < to) to--;
            if (to < 0) to = 0;
            if (to > _all.Count - 1) to = _all.Count - 1;
            if (from == to) return;

            _all.RemoveAt(from);
            _all.Insert(to, src);

            SaveOrder();
            Render();
        }

        private void SaveOrder()
        {
            List<string> order = new List<string>();
            foreach (AppEntry en in _all) order.Add(en.FileName);

            // 手工拖过顺序，就回到"手动"模式，否则下次重排会把拖拽结果冲掉
            _cfg.Sort = "manual";
            _cfg.Order = order;
            _cfg.Save(_cfgPath);
        }

        private ContextMenuStrip NewMenu()
        {
            ContextMenuStrip cm = new ContextMenuStrip();
            cm.Font = new Font("Microsoft YaHei UI", 9f);
            cm.ShowImageMargin = false;
            cm.BackColor = Theme.Card;
            cm.ForeColor = Theme.Text;
            cm.Renderer = new ThemeRenderer();
            return cm;
        }

        [DllImport("user32.dll")]
        private static extern IntPtr WindowFromPoint(POINT p);

        [StructLayout(LayoutKind.Sequential)]
        private struct POINT { public int X; public int Y; }

        // 鼠标是不是停在自家菜单（含子菜单）上：菜单开着时不能自动收起，
        // 否则菜单还没点完，面板先收成一条，再点"启动位置"就变成整块黑色空壳
        private static bool CursorOverMenu(Point cur)
        {
            try
            {
                IntPtr h = WindowFromPoint(new POINT { X = cur.X, Y = cur.Y });
                if (h == IntPtr.Zero) return false;
                Control c = Control.FromHandle(h);
                while (c != null)
                {
                    if (c is ToolStripDropDown) return true;
                    c = c.Parent;
                }
            }
            catch { }
            return false;
        }

        // 子菜单是独立的 ToolStripDropDown，得把颜色一层层刷下去，
        // 否则会出现"主菜单白字、子菜单黑字"
        private void StyleMenuItems(ToolStripItemCollection items)
        {
            foreach (ToolStripItem it in items)
            {
                it.ForeColor = Theme.Text;
                it.BackColor = Theme.Card;

                ToolStripMenuItem mi = it as ToolStripMenuItem;
                if (mi != null)
                {
                    mi.DropDown.BackColor = Theme.Card;
                    mi.DropDown.ForeColor = Theme.Text;
                    mi.DropDown.Renderer = new ThemeRenderer();
                    StyleMenuItems(mi.DropDownItems);
                }
            }
        }

        private void FinishMenu(ContextMenuStrip cm)
        {
            StyleMenuItems(cm.Items);
        }

        private void ShowTileMenu(IconTile tile)
        {
            AppEntry en = tile.Entry;

            // 右键点到的图标不在选择集里，就退回单选它
            List<IconTile> sel = SelectedTiles();
            if (!sel.Contains(tile))
            {
                ClearSelection();
                tile.Selected = true;
                sel = new List<IconTile>();
                sel.Add(tile);
            }

            ContextMenuStrip cm = NewMenu();

            // 系统页面是只读的：只给打开和定位，不给改名/归类/隐藏/删除
            if (_page == 1)
            {
                if (sel.Count > 1)
                {
                    ToolStripMenuItem head = new ToolStripMenuItem("已选 " + sel.Count + " 项");
                    head.Enabled = false;
                    cm.Items.Add(head);
                    cm.Items.Add(new ToolStripSeparator());
                    List<IconTile> batch = sel;
                    cm.Items.Add("打开全部", null, delegate
                    {
                        foreach (IconTile t in batch) Launch(t.Entry.FilePath, false);
                    });
                    cm.Items.Add(new ToolStripSeparator());
                    List<IconTile> batchAdd = sel;
                    cm.Items.Add("添加到我的页面", null, delegate { AddToMine(batchAdd); });
                    cm.Items.Add(new ToolStripSeparator());
                    cm.Items.Add("选择全部", null, delegate { SelectAllTiles(); });
                    cm.Items.Add("取消多选", null, delegate { ClearSelection(); });
                }
                else
                {
                    cm.Items.Add("打开", null, delegate { Launch(en.FilePath, false); });
                    if (en.Aumid == null) cm.Items.Add("以管理员身份运行", null, delegate { Launch(en.FilePath, true); });
                    cm.Items.Add(new ToolStripSeparator());
                    List<IconTile> oneAdd = new List<IconTile>();
                    oneAdd.Add(tile);
                    cm.Items.Add("添加到我的页面", null, delegate { AddToMine(oneAdd); });
                    cm.Items.Add(new ToolStripSeparator());

                    if (en.Aumid == null)
                    {
                        cm.Items.Add("打开文件所在位置", null, delegate
                        {
                            try { Process.Start("explorer.exe", "/select,\"" + en.FilePath + "\""); }
                            catch { }
                        });
                        cm.Items.Add(new ToolStripMenuItem("复制路径", null, delegate
                        {
                            try { Clipboard.SetText(en.FilePath); } catch { }
                        }));
                        cm.Items.Add(new ToolStripSeparator());
                    }

                    // 分类：系统页有自己的记录，改的是它显示在哪个组，不会动系统里的东西
                    // 字母视图下没有分类可言，就不给这个入口
                    if (_cfg.SysView != "letter")
                    {
                        ToolStripMenuItem miSysGroup = new ToolStripMenuItem("归类到");
                        foreach (string g in _cfg.Groups)
                        {
                            string gg = g;
                            ToolStripMenuItem it = new ToolStripMenuItem(g);
                            it.Checked = string.Equals(en.Group, gg, StringComparison.OrdinalIgnoreCase);
                            it.Click += delegate { SetSystemGroup(en, gg); };
                            miSysGroup.DropDownItems.Add(it);
                        }
                        miSysGroup.DropDownItems.Add(new ToolStripSeparator());
                        miSysGroup.DropDownItems.Add("新建分类…", null, delegate { NewSystemGroupFor(en); });
                        miSysGroup.DropDownItems.Add("恢复自动识别", null, delegate
                        {
                            _cfg.SysGroup.Remove(en.FileName);
                            _cfg.Save(_cfgPath);
                            Rebuild();
                        });
                        cm.Items.Add(miSysGroup);
                    }

                    cm.Items.Add(new ToolStripSeparator());
                    ToolStripMenuItem tip = new ToolStripMenuItem("系统应用，只读");
                    tip.Enabled = false;
                    cm.Items.Add(tip);
                }

                FinishMenu(cm);
                cm.Show(Cursor.Position);
                return;
            }

            if (sel.Count > 1)
            {
                ToolStripMenuItem head = new ToolStripMenuItem("已选 " + sel.Count + " 项");
                head.Enabled = false;
                cm.Items.Add(head);
                cm.Items.Add(new ToolStripSeparator());

                List<IconTile> batch = sel;
                cm.Items.Add("打开全部", null, delegate
                {
                    foreach (IconTile t in batch) Launch(t.Entry.FilePath, false);
                });
                cm.Items.Add("仅从面板隐藏", null, delegate { HideEntries(batch); });
                cm.Items.Add("删除快捷方式", null, delegate { DeleteEntries(batch); });

                cm.Items.Add(new ToolStripSeparator());
                cm.Items.Add("选择全部", null, delegate { SelectAllTiles(); });
                cm.Items.Add("取消多选", null, delegate { ClearSelection(); });

                FinishMenu(cm);
                cm.Show(Cursor.Position);
                return;
            }

            cm.Items.Add("打开", null, delegate { Launch(en.FilePath, false); });
            cm.Items.Add("以管理员身份运行", null, delegate { Launch(en.FilePath, true); });
            cm.Items.Add(new ToolStripSeparator());
            cm.Items.Add("打开文件所在位置", null, delegate
            {
                try { Process.Start("explorer.exe", "/select,\"" + en.FilePath + "\""); }
                catch { }
            });
            cm.Items.Add("重命名显示名…", null, delegate { RenameEntry(en); });

            ToolStripMenuItem miGroup = new ToolStripMenuItem("归类到");
            foreach (string g in _cfg.Groups)
            {
                string gg = g;
                ToolStripMenuItem it = new ToolStripMenuItem(g);
                it.Checked = string.Equals(en.Group, gg, StringComparison.OrdinalIgnoreCase);
                it.Click += delegate { SetGroup(en, gg); };
                miGroup.DropDownItems.Add(it);
            }
            miGroup.DropDownItems.Add(new ToolStripSeparator());
            miGroup.DropDownItems.Add("新建分类…", null, delegate { NewGroupFor(en); });
            miGroup.DropDownItems.Add("恢复自动识别", null, delegate
            {
                _cfg.ItemGroup.Remove(en.FileName);
                _cfg.Save(_cfgPath);
                Rebuild();
            });
            cm.Items.Add(miGroup);

            cm.Items.Add(new ToolStripSeparator());
            cm.Items.Add("仅从面板隐藏", null, delegate
            {
                _cfg.Hidden.Add(en.FileName);
                _cfg.Save(_cfgPath);
                Rebuild();
            });
            if (_cfg.Names.ContainsKey(en.FileName))
            {
                cm.Items.Add("恢复原名称", null, delegate
                {
                    _cfg.Names.Remove(en.FileName);
                    _cfg.Save(_cfgPath);
                    Rebuild();
                });
            }
            cm.Items.Add("删除快捷方式", null, delegate { DeleteEntries(new List<IconTile>(new IconTile[] { tile })); });

            if (en.Broken)
            {
                cm.Items.Add(new ToolStripSeparator());
                ToolStripMenuItem warn = new ToolStripMenuItem("目标程序已丢失");
                warn.Enabled = false;
                cm.Items.Add(warn);
            }

            FinishMenu(cm);
            cm.Show(Cursor.Position);
        }

        // 系统页面的分类：只记在 panel.cfg 里，不影响开始菜单
        private void SetSystemGroup(AppEntry en, string group)
        {
            if (group == null || group.Length == 0) return;
            _cfg.AddGroup(group);
            _cfg.SysGroup[en.FileName] = group;
            _cfg.Save(_cfgPath);
            Rebuild();
        }

        private void NewSystemGroupFor(AppEntry en)
        {
            using (PromptDialog dlg = new PromptDialog("新建分类", "分类名称：", "", _scale))
            {
                if (dlg.ShowDialog(this) != DialogResult.OK) return;
                string v = dlg.Value;
                if (v == null) return;
                v = v.Trim();
                if (v.Length == 0) return;
                SetSystemGroup(en, v);
            }
        }

        // 系统页的条目复制一份到「我的」页面（Apps 文件夹）：快捷方式直接拷，
        // 商店应用没有文件，就现造一个指向 shell:AppsFolder\AUMID 的 .lnk
        private void AddToMine(List<IconTile> tiles)
        {
            if (tiles == null || tiles.Count == 0) return;
            try { if (!Directory.Exists(_appsDir)) Directory.CreateDirectory(_appsDir); }
            catch { }

            int ok = 0;
            string lastErr = null;
            foreach (IconTile t in tiles)
            {
                AppEntry en = t.Entry;
                try
                {
                    if (en.Aumid != null)
                    {
                        string name = SafeFileName(en.DisplayName);
                        string dst = UniquePath(Path.Combine(_appsDir, name + ".lnk"));
                        Type wt = Type.GetTypeFromProgID("WScript.Shell");
                        if (wt == null) throw new Exception("系统缺少 WScript.Shell");
                        object sh = Activator.CreateInstance(wt);
                        try
                        {
                            object sc = wt.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, sh, new object[] { dst });
                            wt.InvokeMember("TargetPath", BindingFlags.SetProperty, null, sc, new object[] { "explorer.exe" });
                            wt.InvokeMember("Arguments", BindingFlags.SetProperty, null, sc,
                                new object[] { "\"shell:AppsFolder\\" + en.Aumid + "\"" });
                            wt.InvokeMember("Description", BindingFlags.SetProperty, null, sc, new object[] { en.DisplayName });
                            wt.InvokeMember("Save", BindingFlags.InvokeMethod, null, sc, null);
                        }
                        finally { try { Marshal.ReleaseComObject(sh); } catch { } }
                    }
                    else
                    {
                        string dst = UniquePath(Path.Combine(_appsDir, Path.GetFileName(en.FilePath)));
                        File.Copy(en.FilePath, dst, false);
                    }
                    ok++;
                }
                catch (Exception ex) { lastErr = ex.Message; }
            }

            if (ok > 0 && _tray != null && _tray.Visible)
            {
                try { _tray.ShowBalloonTip(1200, "已添加到我的页面", "共 " + ok + " 项", ToolTipIcon.None); }
                catch { }
            }
            if (ok == 0 && lastErr != null)
                MessageBox.Show(this, "添加失败：\r\n" + lastErr, "添加到我的页面", MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }

        private static string SafeFileName(string s)
        {
            if (string.IsNullOrEmpty(s)) return "快捷方式";
            char[] bad = Path.GetInvalidFileNameChars();
            StringBuilder sb = new StringBuilder(s.Length);
            foreach (char c in s) sb.Append(Array.IndexOf(bad, c) >= 0 ? '_' : c);
            string r = sb.ToString().Trim();
            if (r.Length == 0) r = "快捷方式";
            return r.Length > 100 ? r.Substring(0, 100) : r;
        }

        // App 文件夹里已有同名文件就加序号，绝不覆盖用户自己的东西
        private void RenameEntry(AppEntry en)
        {
            string cur = en.DisplayName;
            using (PromptDialog dlg = new PromptDialog("重命名", "面板上显示的名称：", cur, _scale))
            {
                if (dlg.ShowDialog(this) != DialogResult.OK) return;
                string v = dlg.Value;
                if (v.Length == 0) _cfg.Names.Remove(en.FileName);
                else _cfg.Names[en.FileName] = v;
                _cfg.Save(_cfgPath);
                Rebuild();
            }
        }

        private void SetGroup(AppEntry en, string group)
        {
            if (group == null || group.Length == 0) return;
            _cfg.AddGroup(group);
            _cfg.ItemGroup[en.FileName] = group;
            _cfg.Save(_cfgPath);
            Rebuild();
        }

        private void NewGroupFor(AppEntry en)
        {
            using (PromptDialog dlg = new PromptDialog("新建分类", "分类名称（例如：游戏、设计）：", "", _scale))
            {
                if (dlg.ShowDialog(this) != DialogResult.OK) return;
                string v = dlg.Value;
                if (v.Length == 0) return;
                SetGroup(en, v);
            }
        }

        /// 删除一个或多个快捷方式：直接删，不弹确认；
/// 只删快捷方式本身，Apps 文件夹里的目标程序不动。
        private void DeleteEntries(List<IconTile> tiles)
        {
            if (tiles == null || tiles.Count == 0) return;

            List<string> errs = new List<string>();
            int ok = 0;
            foreach (IconTile t in tiles)
            {
                if (t == null || t.Entry == null) continue;
                AppEntry en = t.Entry;
                try
                {
                    if (File.Exists(en.FilePath))
                    {
                        // 不弹确认，但扔进回收站 —— 手滑删错还能捡回来
                        Microsoft.VisualBasic.FileIO.FileSystem.DeleteFile(
                            en.FilePath,
                            Microsoft.VisualBasic.FileIO.UIOption.OnlyErrorDialogs,
                            Microsoft.VisualBasic.FileIO.RecycleOption.SendToRecycleBin);
                    }
                }
                catch (Exception ex)
                {
                    errs.Add(en.FileName + "：" + ex.Message);
                    continue;
                }
                ok++;
                _cfg.Names.Remove(en.FileName);
                _cfg.ItemGroup.Remove(en.FileName);
                _cfg.Hidden.Remove(en.FileName);
            }

            if (ok > 0)
            {
                try { _cfg.Save(_cfgPath); } catch { }
            }

            _selAnchor = null;
            Rebuild();

            if (errs.Count > 0)
            {
                MessageBox.Show(this,
                    "有 " + errs.Count + " 个没能删除：\r\n\r\n" + string.Join("\r\n", errs.ToArray()),
                    "删除", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            }
        }

        private void HideEntries(List<IconTile> tiles)
        {
            if (tiles == null || tiles.Count == 0) return;
            foreach (IconTile t in tiles)
            {
                if (t == null || t.Entry == null) continue;
                _cfg.Hidden.Add(t.Entry.FileName);
            }
            try { _cfg.Save(_cfgPath); } catch { }
            _selAnchor = null;
            Rebuild();
        }

        // ---------- 联网更新 ----------
        // silent = 启动时自动检查，失败不弹窗、不打断
        private void CheckForUpdate(bool silent)
        {
            if (_updateChecking) return;
            _updateChecking = true;
            string repo = _cfg.UpdateRepo;
            string source = _cfg.UpdateSource;
            string api = _cfg.UpdateApi;

            SetUpdateBadge("检查更新中…", false);

            System.Threading.Thread th = new System.Threading.Thread(delegate()
            {
                Updater.UpdateInfo info = Updater.Check(repo, source, api);
                try
                {
                    BeginInvoke(new Action(delegate()
                    {
                        _updateChecking = false;
                        OnUpdateChecked(info, silent);
                    }));
                }
                catch { _updateChecking = false; }
            });
            th.IsBackground = true;
            th.Start();
        }

        // 标题栏右侧那个小提示：有空字符串就隐藏
        private void SetUpdateBadge(string text, bool hot)
        {
            if (_titleBar == null || _titleBar.IsDisposed) return;
            try
            {
                _titleBar.BadgeHot = hot;
                _titleBar.BadgeText = text;
            }
            catch { }
        }

        // 点标题栏的提示：有新版本就走确认，没有就再查一次
        private void OnUpdateBadgeClick()
        {
            Updater.UpdateInfo info = _pendingUpdate;
            if (info != null && Updater.CompareVersion(info.Version, Updater.CurrentVersion) > 0)
            {
                PromptUpdate(info);
                return;
            }
            CheckForUpdate(false);
        }

        private void OnUpdateChecked(Updater.UpdateInfo info, bool silent)
        {
            if (!info.Ok)
            {
                SetUpdateBadge("", false);
                if (!silent)
                    MessageBox.Show(this, info.Error, "检查更新", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }

            int cmp = Updater.CompareVersion(info.Version, Updater.CurrentVersion);
            if (cmp <= 0)
            {
                _pendingUpdate = null;
                SetUpdateBadge("已是最新 v" + Updater.CurrentVersion, false);
                if (!silent)
                    MessageBox.Show(this, cmp == 0
                        ? "已经是最新版本（v" + Updater.CurrentVersion + "）。"
                        : "线上版本（v" + info.Version + "）比本地旧，不需要更新。",
                        "检查更新", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }

            // 只留一个可点的提示，不再弹窗打断（"以后再说"过的版本也照样提示，
            // 点一下才会问要不要装）
            _pendingUpdate = info;
            SetUpdateBadge("发现 v" + info.Version + "，点此更新", true);

            if (silent) return;
            PromptUpdate(info);
        }

        private void PromptUpdate(Updater.UpdateInfo info)
        {
            string msg = "发现新版本 v" + info.Version + "（当前 v" + Updater.CurrentVersion + "）";
            if (info.Title.Length > 0 && !string.Equals(Updater.Normalize(info.Title), info.Version, StringComparison.OrdinalIgnoreCase))
                msg += "\r\n" + info.Title;

            string notes = (info.Notes ?? "").Trim();
            if (notes.Length > 0)
            {
                if (notes.Length > 700) notes = notes.Substring(0, 700) + "…";
                msg += "\r\n\r\n更新说明：\r\n" + notes;
            }
            msg += "\r\n\r\n现在下载并更新吗？更新时面板会关一下，装好后自动重新打开。";

            DialogResult dr = MessageBox.Show(this, msg, "发现新版本", MessageBoxButtons.YesNoCancel, MessageBoxIcon.Question);
            if (dr == DialogResult.Cancel)
            {
                return;
            }
            if (dr == DialogResult.No)
            {
                _cfg.SkipUpdate = info.Version;
                try { _cfg.Save(_cfgPath); } catch { }
                return;
            }
            StartUpdate(info);
        }

        private void StartUpdate(Updater.UpdateInfo info)
        {
            string dir = Path.Combine(Path.GetTempPath(), "LauncherUpdate");
            string newExe = Path.Combine(dir, Path.GetFileName(Application.ExecutablePath));
            try
            {
                if (Directory.Exists(dir)) Directory.Delete(dir, true);
                Directory.CreateDirectory(dir);
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, "无法准备临时目录：\r\n" + ex.Message, "更新", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }

            UpdateProgressForm pf = new UpdateProgressForm("更新到 v" + info.Version, "正在下载新版本…", _scale);
            pf.Show(this);
            pf.SetProgress(0, 0);

            string url = info.Url;
            System.Threading.Thread th = new System.Threading.Thread(delegate()
            {
                string err = "";
                bool ok = Updater.Download(url, newExe, delegate(long done, long total)
                {
                    if (pf != null && !pf.IsDisposed) pf.SetProgress(done, total);
                }, out err);

                try
                {
                    BeginInvoke(new Action(delegate()
                    {
                        try { pf.Close(); pf.Dispose(); } catch { }
                        if (!ok)
                        {
                            MessageBox.Show(this, "下载失败：\r\n" + err +
                                "\r\n\r\n也可以自己到 GitHub 下载最新版覆盖。", "更新",
                                MessageBoxButtons.OK, MessageBoxIcon.Warning);
                            return;
                        }
                        ApplyUpdateAndRestart(newExe);
                    }));
                }
                catch { }
            });
            th.IsBackground = true;
            th.Start();
        }

        // 自己替换自己：exe 在运行中无法覆盖，交给一个批处理等进程退出后再拷
        private void ApplyUpdateAndRestart(string newExe)
        {
            string err;
            if (!Updater.LaunchInstaller(newExe, Application.ExecutablePath, out err))
            {
                MessageBox.Show(this, "自动更新启动失败：\r\n" + err +
                    "\r\n\r\n请手动把下载的文件覆盖到：\r\n" + Application.ExecutablePath, "更新",
                    MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }

            _closingForRestart = true;
            Close();
        }

        private void ShowMoreMenu()
        {
            ContextMenuStrip cm = NewMenu();

            cm.Items.Add("检查更新（当前 v" + Updater.CurrentVersion + "）", null, delegate { CheckForUpdate(false); });
            cm.Items.Add(new ToolStripSeparator());

            ToolStripMenuItem openItem = new ToolStripMenuItem("打开方式");
            AddOpenItem(openItem, "双击打开", false);
            AddOpenItem(openItem, "单击打开", true);
            cm.Items.Add(openItem);

            ToolStripMenuItem afterItem = new ToolStripMenuItem("启动后");
            AddAfterItem(afterItem, "自动最小化面板", true);
            AddAfterItem(afterItem, "面板保持不动", false);
            cm.Items.Add(afterItem);

            ToolStripMenuItem sizeItem = new ToolStripMenuItem("图标大小");
            AddSizeItem(sizeItem, "小", 32);
            AddSizeItem(sizeItem, "中", 48);
            AddSizeItem(sizeItem, "大", 64);
            cm.Items.Add(sizeItem);

            ToolStripMenuItem posItem = new ToolStripMenuItem("启动位置");
            AddPosItem(posItem, "屏幕底部", "bottom");
            AddPosItem(posItem, "屏幕顶部", "top");
            AddPosItem(posItem, "屏幕居中", "center");
            AddPosItem(posItem, "左上角", "topleft");
            AddPosItem(posItem, "左下角", "bottomleft");
            AddPosItem(posItem, "右上角", "topright");
            AddPosItem(posItem, "右下角", "bottomright");
            AddPosItem(posItem, "记住上次位置", "remember");
            cm.Items.Add(posItem);

            ToolStripMenuItem themeItem = new ToolStripMenuItem("主题");
            AddThemeItem(themeItem, "浅色", "light");
            AddThemeItem(themeItem, "深色", "dark");
            AddThemeItem(themeItem, "跟随系统", "system");
            cm.Items.Add(themeItem);

            // 贴边收起 / 开机启动 / 托盘
            ToolStripMenuItem edgeItem = new ToolStripMenuItem("贴边自动收起");
            edgeItem.Checked = _cfg.EdgeHide;
            edgeItem.Click += delegate
            {
                _cfg.EdgeHide = !_cfg.EdgeHide;
                _cfg.Save(_cfgPath);
                edgeItem.Checked = _cfg.EdgeHide;
                ApplyEdgeHideMode();
                SyncTrayMenu();
            };
            cm.Items.Add(edgeItem);

            ToolStripMenuItem bootItem = new ToolStripMenuItem("开机启动");
            bootItem.Checked = AutoStartEnabled();
            bootItem.Click += delegate
            {
                bool on = !AutoStartEnabled();
                SetAutoStart(on);
                _cfg.AutoStart = on;
                _cfg.Save(_cfgPath);
                bootItem.Checked = on;
                SyncTrayMenu();
            };
            cm.Items.Add(bootItem);

            ToolStripMenuItem trayItem = new ToolStripMenuItem("在任务栏通知区域显示");
            trayItem.Checked = _cfg.TrayIcon;
            trayItem.Click += delegate
            {
                _cfg.TrayIcon = !_cfg.TrayIcon;
                _cfg.Save(_cfgPath);
                trayItem.Checked = _cfg.TrayIcon;
                if (_tray != null)
                {
                    _tray.Visible = _cfg.TrayIcon;
                    // 新图标常常被系统塞进 ^ 折叠区，提醒一下免得以为没生效
                    if (_cfg.TrayIcon)
                        try { _tray.ShowBalloonTip(4000, "快捷启动面板", "已在任务栏通知区域显示。如果没看到，点任务栏右下角的 ^ 找一下，也可以把它拖到任务栏上。", ToolTipIcon.Info); }
                        catch { }
                }
            };
            cm.Items.Add(trayItem);

            ToolStripMenuItem sysFirstItem = new ToolStripMenuItem("系统页排在第一页");
            sysFirstItem.Checked = _cfg.SysFirst;
            sysFirstItem.Click += delegate
            {
                _cfg.SysFirst = !_cfg.SysFirst;
                _cfg.Save(_cfgPath);
                sysFirstItem.Checked = _cfg.SysFirst;
                if (_titleBar != null)
                {
                    _titleBar.SysFirst = _cfg.SysFirst;
                    _titleBar.Invalidate();
                }
            };
            cm.Items.Add(sysFirstItem);

            cm.Items.Add(new ToolStripSeparator());
            cm.Items.Add("退出", null, delegate { QuitApp(); });

            FinishMenu(cm);
            cm.Show(_btnMore, new Point(0, _btnMore.Height + 4));
        }

        private void AddSortItem(ToolStripMenuItem parent, string label, string key)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = string.Equals((_cfg.Sort ?? "manual"), key, StringComparison.OrdinalIgnoreCase);
            it.Click += delegate
            {
                if (string.Equals((_cfg.Sort ?? "manual"), key, StringComparison.OrdinalIgnoreCase)) return;
                _cfg.Sort = key;
                _cfg.Save(_cfgPath);
                // 重新从磁盘读一遍再排，切回手动时才能恢复成原来的拖拽顺序
                Rebuild();
            };
            parent.DropDownItems.Add(it);
        }

        private void AddOpenItem(ToolStripMenuItem parent, string label, bool single)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = (_cfg.SingleClick == single);
            it.Click += delegate
            {
                if (_cfg.SingleClick == single) return;
                _cfg.SingleClick = single;
                IconTile.SingleClickOpen = single;
                _cfg.Bounds = (WindowState == FormWindowState.Normal) ? Bounds : RestoreBounds;
                _cfg.Save(_cfgPath);
            };
            parent.DropDownItems.Add(it);
        }

        private void AddAfterItem(ToolStripMenuItem parent, string label, bool on)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = (_cfg.MinimizeOnLaunch == on);
            it.Click += delegate
            {
                if (_cfg.MinimizeOnLaunch == on) return;
                _cfg.MinimizeOnLaunch = on;
                _cfg.Bounds = (WindowState == FormWindowState.Normal) ? Bounds : RestoreBounds;
                _cfg.Save(_cfgPath);
            };
            parent.DropDownItems.Add(it);
        }

        private void AddThemeItem(ToolStripMenuItem parent, string label, string key)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = string.Equals((_cfg.Theme ?? "system"), key, StringComparison.OrdinalIgnoreCase);
            it.Click += delegate
            {
                if (string.Equals((_cfg.Theme ?? "system"), key, StringComparison.OrdinalIgnoreCase)) return;
                _cfg.Theme = key;
                _cfg.Bounds = (WindowState == FormWindowState.Normal) ? Bounds : RestoreBounds;
                _cfg.Save(_cfgPath);
                RestartSelf();
            };
            parent.DropDownItems.Add(it);
        }

        // 重启自己，让所有控件按新主题重新构建
        private void RestartSelf()
        {
            try
            {
                ProcessStartInfo psi = new ProcessStartInfo(Application.ExecutablePath);
                psi.WorkingDirectory = _appDir;
                Process.Start(psi);
            }
            catch { }
            _closingForRestart = true;
            Close();
        }

        private void AddPosItem(ToolStripMenuItem parent, string label, string key)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = string.Equals((_cfg.StartPos ?? "bottom"), key, StringComparison.OrdinalIgnoreCase);
            it.Click += delegate
            {
                _cfg.StartPos = key;
                if (key != "remember") ApplyStartPos();
                _cfg.Bounds = (WindowState == FormWindowState.Normal) ? Bounds : RestoreBounds;
                _cfg.Save(_cfgPath);
            };
            parent.DropDownItems.Add(it);
        }

        private void AddSizeItem(ToolStripMenuItem parent, string label, int size)
        {
            ToolStripMenuItem it = new ToolStripMenuItem(label);
            it.Checked = (_cfg.IconSize == size);
            it.Click += delegate
            {
                if (_cfg.IconSize == size) return;
                _cfg.IconSize = size;
                _cfg.Save(_cfgPath);
                RebuildWithIcons();
            };
            parent.DropDownItems.Add(it);
        }

        private void OpenFolder()
        {
            try { Process.Start("explorer.exe", "\"" + _appsDir + "\""); }
            catch { }
        }

        private void OnSearchKeyDown(object sender, KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Escape)
            {
                CloseSearch();
                e.Handled = true;
            }
        }

        private void OnFormKeyDown(object sender, KeyEventArgs e)
        {
            if (e.Control && e.KeyCode == Keys.F)
            {
                OpenSearch();
                _search.SelectAll();
                e.Handled = true;
            }
        }

        // ---------- 拖放 ----------
        private void OnDragEnter(object sender, DragEventArgs e)
        {
            if (e.Data.GetDataPresent(DataFormats.FileDrop)) e.Effect = DragDropEffects.Copy;
            else e.Effect = DragDropEffects.None;
        }

        private void OnDragDrop(object sender, DragEventArgs e)
        {
            if (!e.Data.GetDataPresent(DataFormats.FileDrop)) return;
            string[] files = e.Data.GetData(DataFormats.FileDrop) as string[];
            if (files == null) return;

            // 拖进来的东西都是往「我的」里加，先切回那一页
            if (_page == 1) SwitchPage(0);

            int added = 0;
            int skipped = 0;
            foreach (string f in files)
            {
                if (!File.Exists(f)) { skipped++; continue; }
                string ext = Path.GetExtension(f).ToLowerInvariant();
                if (ext != ".lnk" && ext != ".url" && ext != ".exe" && ext != ".bat" && ext != ".cmd")
                {
                    skipped++;
                    continue;
                }
                try
                {
                    string dest = UniquePath(Path.Combine(_appsDir, Path.GetFileName(f)));
                    File.Copy(f, dest, false);
                    added++;
                }
                catch { skipped++; }
            }

            if (added > 0) Rebuild();
            if (skipped > 0)
            {
                MessageBox.Show(this,
                    string.Format("已添加 {0} 个，跳过 {1} 个。\r\n\r\n只支持 .lnk / .url / .exe / .bat / .cmd。", added, skipped),
                    "添加完成", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
        }

        private static string UniquePath(string path)
        {
            if (!File.Exists(path)) return path;
            string dir = Path.GetDirectoryName(path);
            string name = Path.GetFileNameWithoutExtension(path);
            string ext = Path.GetExtension(path);
            for (int i = 2; i < 1000; i++)
            {
                string p = Path.Combine(dir, string.Format("{0} ({1}){2}", name, i, ext));
                if (!File.Exists(p)) return p;
            }
            return Path.Combine(dir, Guid.NewGuid().ToString("N") + ext);
        }

        // ---------- 文件监听 ----------
        private void SetupWatcher()
        {
            _debounce = new Timer();
            _debounce.Interval = 400;
            _debounce.Tick += delegate
            {
                _debounce.Stop();
                Rebuild();
            };

            try
            {
                _watcher = new FileSystemWatcher(_appsDir);
                _watcher.IncludeSubdirectories = false;
                _watcher.NotifyFilter = NotifyFilters.FileName | NotifyFilters.LastWrite |
                                        NotifyFilters.Size | NotifyFilters.CreationTime |
                                        NotifyFilters.DirectoryName;
                _watcher.Created += OnFsEvent;
                _watcher.Deleted += OnFsEvent;
                _watcher.Changed += OnFsEvent;
                _watcher.Renamed += OnFsEvent;
                _watcher.EnableRaisingEvents = true;
            }
            catch
            {
                _watcher = null;
            }
        }

        private void OnFsEvent(object sender, FileSystemEventArgs e)
        {
            if (!IsHandleCreated || IsDisposed) return;
            try
            {
                BeginInvoke((MethodInvoker)delegate
                {
                    _debounce.Stop();
                    _debounce.Start();
                });
            }
            catch { }
        }

        // ---------- 收尾 ----------
        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int val, int size);

        [DllImport("psapi.dll")]
        private static extern int EmptyWorkingSet(IntPtr hProc);

        [DllImport("kernel32.dll")]
        private static extern bool SetProcessWorkingSetSize(IntPtr hProc, IntPtr min, IntPtr max);

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();

        private Timer _trimTimer;
        private int _trimBoost;      // 启动后多清几次，把刚加载的图标页换出去
        private int _lastTrimTick;

        // 把暂时用不到的页面换出内存：界面重建、收起、启动完成后各清一次
        private void ScheduleTrim()
        {
            ScheduleTrim(1200);
        }

        private void ScheduleTrim(int delay)
        {
            try
            {
                if (_trimTimer == null)
                {
                    _trimTimer = new Timer();
                    _trimTimer.Tick += delegate
                    {
                        _trimTimer.Stop();
                        TrimMemory();
                    };
                }
                _trimTimer.Stop();
                _trimTimer.Interval = delay;
                _trimTimer.Start();
            }
            catch { }
        }

        private void TrimMemory()
        {
            try
            {
                if (IsDisposed || Disposing) return;
                _lastTrimTick = Environment.TickCount;
                GC.Collect(2, GCCollectionMode.Forced, true);
                GC.WaitForPendingFinalizers();
                GC.Collect(2, GCCollectionMode.Forced, true);
                IntPtr h = Process.GetCurrentProcess().Handle;
                try { SetProcessWorkingSetSize(h, new IntPtr(-1), new IntPtr(-1)); }
                catch { }
                try { EmptyWorkingSet(h); }
                catch { }
            }
            catch { }
            if (_trimBoost > 0)
            {
                _trimBoost--;
                ScheduleTrim(2000);
            }
        }

        // 空闲（收起或不在前台）时每 10 秒把内存换出一次
        private void IdleTrimTick()
        {
            int now = Environment.TickCount;
            if (_lastTrimTick == 0) { _lastTrimTick = now; return; }
            if (now - _lastTrimTick < 10000) return;
            if (!Visible) return;
            bool foreground = GetForegroundWindow() == Handle;
            if (foreground && !_edgeHidden) return;
            TrimMemory();
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            ApplyDarkTitleBar();
            ApplyRoundCorner();
        }

        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            ApplyDarkTitleBar();
            ApplyRoundCorner();
            _trimBoost = 4;
            ScheduleTrim(1500);
        }

        // 窗口圆角：先让系统裁（Win11 平滑），再用 Region 兜底（无边框窗口系统不裁）
        private void ApplyRoundCorner()
        {
            try
            {
                int round = 2;   // DWMWCP_ROUND
                DwmSetWindowAttribute(Handle, 33, ref round, 4);
            }
            catch { }
            ApplyRoundRegion();
        }

        private void ApplyRoundRegion()
        {
            try
            {
                if (_edgeHidden) return;   // 贴边收起时是一条窄条，不裁圆角
                if (WindowState == FormWindowState.Maximized)
                {
                    if (Region != null) { Region old = Region; Region = null; old.Dispose(); }
                    return;
                }
                if (Width <= 0 || Height <= 0) return;
                int r = S(10);
                using (GraphicsPath p = DrawUtil.Round(new Rectangle(0, 0, Width, Height), r))
                {
                    Region old = Region;
                    Region = new Region(p);
                    if (old != null) old.Dispose();
                }
            }
            catch { }
        }

        private void ApplyDarkTitleBar()
        {
            if (!Theme.Dark) return;
            try
            {
                int on = 1;
                if (DwmSetWindowAttribute(Handle, 20, ref on, 4) != 0)
                    if (DwmSetWindowAttribute(Handle, 19, ref on, 4) != 0)
                        return;
                // 换个尺寸再换回来，强制系统重绘非客户区
                Size s = Size;
                Size = new Size(s.Width + 1, s.Height);
                Size = s;
            }
            catch { }
        }

        // 拖边缩放结束后存一下窗口位置和大小
        private void SaveBoundsOnly()
        {
            try
            {
                Rectangle save = _edgeHidden ? _edgeOpenBounds
                    : ((WindowState == FormWindowState.Normal) ? Bounds : RestoreBounds);
                if (save.Width < S(200) || save.Height < S(200)) return;
                _cfg.Bounds = save;
                _cfg.Save(_cfgPath);
            }
            catch { }
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            // 用户点关闭 / Alt+F4：不退出，收进托盘或贴边收起（只有托盘「退出」才真结束）
            if (!_reallyQuit && !_closingForRestart && e.CloseReason == CloseReason.UserClosing)
            {
                e.Cancel = true;
                if (_cfg.EdgeHide)
                {
                    try
                    {
                        Rectangle warea = Screen.FromControl(this).WorkingArea;
                        Rectangle b = Bounds;
                        if (b.Bottom < warea.Bottom - S(2) && b.Top > warea.Top + S(2))
                            Bounds = new Rectangle(b.Left, warea.Bottom - b.Height, b.Width, b.Height);
                        _edgeArmed = true;
                        CollapseToEdge();
                    }
                    catch { Hide(); }
                }
                else Hide();
                return;
            }

            // 贴边收起时窗口只是 6px 宽的窄条，别把这个尺寸存进配置
            Rectangle save = _edgeHidden ? _edgeOpenBounds
                : ((WindowState == FormWindowState.Normal) ? Bounds : RestoreBounds);
            if (save.Width >= S(200) && save.Height >= S(200)) _cfg.Bounds = save;
            _cfg.Save(_cfgPath);

            try { Program.StopWatchdog(); } catch { }
            try { if (_tray != null) { _tray.Visible = false; _tray.Dispose(); _tray = null; } } catch { }
            try { if (_edgeTimer != null) { _edgeTimer.Stop(); _edgeTimer.Dispose(); _edgeTimer = null; } } catch { }

            // 关之前把图标缓存同步写一次，保证下次打开是热的
            try { if (_iconStore.Count > 0) SaveIconStore(true); } catch { }

            if (_watcher != null)
            {
                try { _watcher.EnableRaisingEvents = false; _watcher.Dispose(); } catch { }
            }
            if (_debounce != null) { try { _debounce.Dispose(); } catch { } }

            base.OnFormClosing(e);
        }
    }

    // ======================= 入口 =======================
    internal static class Program
    {
        [STAThread]
        private static void Main()
        {
            // 先决定主题，再建窗体（所有控件颜色在构造时读 Theme）
            try
            {
                string dir = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
                Config pre = Config.Load(Path.Combine(dir, "panel.cfg"));
                Theme.Set(ResolveDark(pre.Theme));
            }
            catch { }

            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            // 命令行入口：Launcher.exe --checkupdate 直接查一次并弹结果，
            // 用来排查"为什么没提示更新"
            string[] argv = Environment.GetCommandLineArgs();

            // 守护模式：等主进程退出后把它重新拉起来（任务管理器结束任务也杀不掉）
            for (int i = 1; i < argv.Length; i++)
            {
                if (string.Equals(argv[i], "--watch", StringComparison.OrdinalIgnoreCase) && i + 1 < argv.Length)
                {
                    int wp;
                    if (int.TryParse(argv[i + 1], out wp)) { WatchLoop(wp); return; }
                }
            }

            if (argv.Length > 1 && string.Equals(argv[1], "--checkupdate", StringComparison.OrdinalIgnoreCase))
            {
                RunCheckUpdateCommand();
                return;
            }
            // 开机启动用 --silent：不弹面板，只在托盘待着（没开托盘图标时照常显示窗口）
            for (int i = 1; i < argv.Length; i++)
                if (string.Equals(argv[i], "--silent", StringComparison.OrdinalIgnoreCase)) MainForm.StartSilent = true;

            // 单实例：已经被守护进程拉起来或用户手点，别开出第二个面板
            try
            {
                for (int i = 0; i < 6; i++)
                {
                    bool created;
                    SingleMutex = new System.Threading.Mutex(true, "Local\\LauncherPanelSingle", out created);
                    if (created) break;
                    SingleMutex.Dispose();
                    SingleMutex = null;
                    System.Threading.Thread.Sleep(250);
                }
                if (SingleMutex == null) return;
            }
            catch { }

            StartWatchdog();
            Application.Run(new MainForm());
        }

private static System.Threading.Mutex SingleMutex;

        private static string SelfExe()
        {
            try { return Assembly.GetExecutingAssembly().Location; }
            catch { return Application.ExecutablePath; }
        }

        // ---------- 守护：被任务管理器结束后自动重启 ----------
        // 关键点：守护进程必须「不是我们的子进程」。任务管理器「结束任务」会把整棵进程树
        // 一起结束掉，子进程必死；所以这里借资源管理器（explorer.exe）去启动它，
        // 它的父进程是 explorer，不在我们的进程树里，就能活下来把我们重新拉起来。
        private static readonly string WatchFlagPath = Path.Combine(Path.GetTempPath(), "LauncherQuit.flag");

        private static void StartWatchdog()
        {
            try
            {
                int pid = Process.GetCurrentProcess().Id;
                string exe = SelfExe();
                string dir;
                try { dir = Path.GetDirectoryName(exe); } catch { dir = ""; }

                // 清掉上次留下的临时快捷方式和退出标记
                try
                {
                    foreach (string f in Directory.GetFiles(Path.GetTempPath(), "LauncherWatch_*.lnk"))
                    { try { File.Delete(f); } catch { } }
                }
                catch { }
                try { if (File.Exists(WatchFlagPath)) File.Delete(WatchFlagPath); } catch { }

                string lnk = Path.Combine(Path.GetTempPath(), "LauncherWatch_" + pid + ".lnk");
                if (MakeShortcut(lnk, exe, "--watch " + pid, dir))
                {
                    try
                    {
                        Process.Start("explorer.exe", "\"" + lnk + "\"");
                        // 快捷方式用完就删，别在临时目录留垃圾
                        string toDelete = lnk;
                        System.Threading.ThreadPool.QueueUserWorkItem(delegate
                        {
                            System.Threading.Thread.Sleep(4000);
                            try { File.Delete(toDelete); } catch { }
                        });
                        return;
                    }
                    catch { }
                }

                // 兜底：资源管理器叫不动就直接当子进程起（被进程树结束时会一起死）
                ProcessStartInfo psi = new ProcessStartInfo(exe, "--watch " + pid);
                psi.UseShellExecute = false;
                psi.CreateNoWindow = true;
                psi.WindowStyle = ProcessWindowStyle.Hidden;
                try { psi.WorkingDirectory = dir; } catch { }
                Process.Start(psi);
            }
            catch { }
        }

        /// <summary>真退出时打个「我是正常退出」的标记，守护进程看到就不重启了</summary>
        internal static void StopWatchdog()
        {
            try { File.WriteAllText(WatchFlagPath, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss")); } catch { }
        }

        private static bool MakeShortcut(string lnk, string target, string args, string workDir)
        {
            try
            {
                Type t = Type.GetTypeFromProgID("WScript.Shell");
                if (t == null) return false;
                object sh = Activator.CreateInstance(t);
                object sc = t.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, sh, new object[] { lnk });
                t.InvokeMember("TargetPath", BindingFlags.SetProperty, null, sc, new object[] { target });
                t.InvokeMember("Arguments", BindingFlags.SetProperty, null, sc, new object[] { args });
                if (workDir != null && workDir.Length > 0)
                    t.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, sc, new object[] { workDir });
                t.InvokeMember("Save", BindingFlags.InvokeMethod, null, sc, null);
                return File.Exists(lnk);
            }
            catch { return false; }
        }

        private static void WatchLoop(int pid)
        {
            try
            {
                Process p = Process.GetProcessById(pid);
                p.WaitForExit();
            }
            catch { }

            // 正常退出（托盘「退出」/ 关机 / 更新重启）就别管了
            try
            {
                if (File.Exists(WatchFlagPath))
                {
                    try { File.Delete(WatchFlagPath); } catch { }
                    return;
                }
            }
            catch { }

            // 主进程是被外部强行结束的：拉起来，静默进托盘
            for (int attempt = 0; attempt < 3; attempt++)
            {
                try
                {
                    string exe = SelfExe();
                    ProcessStartInfo psi = new ProcessStartInfo(exe, "--silent");
                    psi.UseShellExecute = false;
                    psi.CreateNoWindow = true;
                    try { psi.WorkingDirectory = Path.GetDirectoryName(exe); } catch { }
                    Process np = Process.Start(psi);
                    if (np != null)
                    {
                        System.Threading.Thread.Sleep(1800);
                        try { if (!np.HasExited) return; }
                        catch { return; }
                    }
                }
                catch { }
                System.Threading.Thread.Sleep(400);
            }
        }

        private static void RunCheckUpdateCommand()
        {
            string repo = Updater.DefaultRepo;
            string source = "github";
            string api = "";
            try
            {
                string dir = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
                Config pre = Config.Load(Path.Combine(dir, "panel.cfg"));
                if (pre.UpdateRepo != null && pre.UpdateRepo.Trim().Length > 0) repo = pre.UpdateRepo.Trim();
                if (pre.UpdateSource != null && pre.UpdateSource.Trim().Length > 0) source = pre.UpdateSource.Trim();
                if (pre.UpdateApi != null) api = pre.UpdateApi.Trim();
            }
            catch { }

            // 加 --apply 就直接下载并替换，不弹确认（也方便自动化）
            bool apply = false;
            string[] argv = Environment.GetCommandLineArgs();
            for (int i = 1; i < argv.Length; i++)
                if (string.Equals(argv[i], "--apply", StringComparison.OrdinalIgnoreCase)) apply = true;

            Updater.UpdateInfo info = Updater.Check(repo, source, api);
            string msg;
            if (!info.Ok)
            {
                msg = "检查更新失败。\r\n\r\n" + info.Error;
            }
            else
            {
                int cmp = Updater.CompareVersion(info.Version, Updater.CurrentVersion);
                msg = "当前版本：v" + Updater.CurrentVersion + "\r\n" +
                      "线上版本：v" + info.Version + "\r\n\r\n" +
                      (cmp > 0 ? "发现新版本，可以更新。" :
                       (cmp == 0 ? "已经是最新版本。" : "本地版本比线上更新。")) +
                      "\r\n\r\n下载地址：\r\n" + info.Url;

                if (apply && cmp > 0)
                {
                    string dir2 = Path.Combine(Path.GetTempPath(), "LauncherUpdate");
                    try
                    {
                        if (Directory.Exists(dir2)) Directory.Delete(dir2, true);
                        Directory.CreateDirectory(dir2);
                    }
                    catch { }
                    string newExe = Path.Combine(dir2, Path.GetFileName(Application.ExecutablePath));
                    string derr;
                    if (!Updater.Download(info.Url, newExe, null, out derr))
                    {
                        MessageBox.Show("下载失败：\r\n" + derr, "更新", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                        return;
                    }
                    string ierr;
                    if (!Updater.LaunchInstaller(newExe, Application.ExecutablePath, out ierr))
                    {
                        MessageBox.Show("替换失败：\r\n" + ierr, "更新", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                        return;
                    }
                    Environment.Exit(0);
                }
            }
            MessageBox.Show(msg, "检查更新", MessageBoxButtons.OK, MessageBoxIcon.Information);
        }

        // 跟随系统：读注册表 AppsUseLightTheme（0 = 深色）
        public static bool ResolveDark(string mode)
        {
            if (string.Equals(mode, "dark", StringComparison.OrdinalIgnoreCase)) return true;
            if (string.Equals(mode, "light", StringComparison.OrdinalIgnoreCase)) return false;
            try
            {
                using (Microsoft.Win32.RegistryKey k = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(
                    @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"))
                {
                    if (k != null)
                    {
                        object v = k.GetValue("AppsUseLightTheme");
                        if (v != null) return Convert.ToInt32(v) == 0;
                    }
                }
            }
            catch { }
            return false;
        }
    }
}










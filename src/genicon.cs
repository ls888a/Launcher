// 生成 launcher.ico —— 一次性的小工具，编译成 genicon.exe 运行
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;

internal static class GenIcon
{
    private static void Main(string[] args)
    {
        if (args.Length < 1)
        {
            Console.WriteLine("usage: genicon.exe <out.ico>");
            return;
        }

        int[] sizes = new int[] { 16, 24, 32, 48, 64, 128, 256 };
        List<int> use = new List<int>();
        List<byte[]> payload = new List<byte[]>();

        foreach (int s in sizes)
        {
            byte[] png = Render(s);
            if (png == null) continue;
            use.Add(s);
            payload.Add(png);
        }

        using (FileStream fs = new FileStream(args[0], FileMode.Create, FileAccess.Write))
        using (BinaryWriter bw = new BinaryWriter(fs))
        {
            bw.Write((short)0);
            bw.Write((short)1);
            bw.Write((short)use.Count);

            int offset = 6 + 16 * use.Count;
            for (int i = 0; i < use.Count; i++)
            {
                bw.Write((byte)(use[i] >= 256 ? 0 : use[i]));
                bw.Write((byte)(use[i] >= 256 ? 0 : use[i]));
                bw.Write((byte)0);
                bw.Write((byte)0);
                bw.Write((short)1);
                bw.Write((short)32);
                bw.Write(payload[i].Length);
                bw.Write(offset);
                offset += payload[i].Length;
            }
            for (int i = 0; i < payload.Count; i++) bw.Write(payload[i]);
        }

        Console.WriteLine("wrote " + args[0]);
    }

    private static byte[] Render(int s)
    {
        try
        {
            using (Bitmap bmp = new Bitmap(s, s, PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(bmp))
                {
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                    g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                    g.Clear(Color.Transparent);

                    int inset = Math.Max(0, s / 32);
                    Rectangle r = new Rectangle(inset, inset, s - inset * 2, s - inset * 2);
                    int rad = Math.Max(2, s / 5);

                    using (GraphicsPath p = Round(r, rad))
                    using (LinearGradientBrush br = new LinearGradientBrush(r,
                        Color.FromArgb(96, 158, 255), Color.FromArgb(28, 90, 224), 55f))
                    {
                        g.FillPath(br, p);
                    }

                    // 四个白色圆角小方块，代表图标网格
                    float pad = s * 0.30f;
                    float gap = s * 0.075f;
                    float cell = (s - pad * 2 - gap) / 2f;
                    float rad2 = Math.Max(1f, cell * 0.28f);

                    using (SolidBrush w = new SolidBrush(Color.White))
                    {
                        for (int i = 0; i < 2; i++)
                        {
                            for (int j = 0; j < 2; j++)
                            {
                                RectangleF cr = new RectangleF(pad + i * (cell + gap), pad + j * (cell + gap), cell, cell);
                                using (GraphicsPath cp = RoundF(cr, rad2))
                                    g.FillPath(w, cp);
                            }
                        }
                    }
                }

                using (MemoryStream ms = new MemoryStream())
                {
                    bmp.Save(ms, ImageFormat.Png);
                    return ms.ToArray();
                }
            }
        }
        catch
        {
            return null;
        }
    }

    private static GraphicsPath Round(Rectangle r, int radius)
    {
        GraphicsPath p = new GraphicsPath();
        int d = radius * 2;
        if (d > r.Width) d = r.Width;
        if (d > r.Height) d = r.Height;
        if (d <= 0) { p.AddRectangle(r); return p; }
        p.AddArc(r.X, r.Y, d, d, 180, 90);
        p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }

    private static GraphicsPath RoundF(RectangleF r, float radius)
    {
        GraphicsPath p = new GraphicsPath();
        float d = radius * 2;
        if (d > r.Width) d = r.Width;
        if (d > r.Height) d = r.Height;
        if (d <= 0) { p.AddRectangle(r); return p; }
        p.AddArc(r.X, r.Y, d, d, 180, 90);
        p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }
}
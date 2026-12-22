// DeskPilot AI run replays: saves a small JPEG of the whole desktop about once a second while a
// task runs, with the mouse position drawn in, so a run can be played back afterwards.
// Frames stay on this PC (%USERPROFILE%\.config\deskdive\replays\<run>\).
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

namespace DeskPilotReplay
{
    public sealed class RunRecorder : IDisposable
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct POINT { public int X; public int Y; }

        [DllImport("user32.dll")]
        private static extern bool GetCursorPos(out POINT p);

        [DllImport("user32.dll")]
        private static extern int GetSystemMetrics(int index);

        [DllImport("user32.dll")]
        private static extern bool SetProcessDPIAware();

        private const int SM_XVIRTUALSCREEN = 76, SM_YVIRTUALSCREEN = 77, SM_CXVIRTUALSCREEN = 78, SM_CYVIRTUALSCREEN = 79;

        private Thread _thread;
        private volatile bool _stop;
        private int _frames;
        private string _dir;
        private readonly object _gate = new object();

        public int IntervalMs = 1000;
        public int MaxWidth = 1600;
        public long Quality = 60;

        public string Folder { get { return _dir; } }
        public int FrameCount { get { return _frames; } }
        public bool IsRunning { get { return _thread != null && _thread.IsAlive; } }
        public string LastError { get; private set; }

        public bool Start(string folder)
        {
            lock (_gate)
            {
                if (!StopCore()) return false;
                try
                {
                    try { SetProcessDPIAware(); } catch { }
                    Directory.CreateDirectory(folder);
                    _dir = folder;
                    _frames = 0;
                    _stop = false;
                    LastError = null;
                    _thread = new Thread(Loop);
                    _thread.IsBackground = true;
                    _thread.Priority = ThreadPriority.BelowNormal;
                    _thread.Name = "DeskPilotReplay";
                    _thread.Start();
                    return true;
                }
                catch (Exception ex)
                {
                    LastError = ex.Message;
                    return false;
                }
            }
        }

        public int Stop()
        {
            lock (_gate) { return StopCore() ? _frames : 0; }
        }

        private bool StopCore()
        {
            _stop = true;
            Thread t = _thread;
            if (t != null && t.IsAlive && !t.Join(4000))
            {
                LastError = "Previous capture is still finishing.";
                return false;
            }
            _thread = null;
            return true;
        }

        private void Loop()
        {
            try
            {
                ImageCodecInfo jpeg = null;
                foreach (ImageCodecInfo c in ImageCodecInfo.GetImageEncoders())
                {
                    if (c.MimeType == "image/jpeg") { jpeg = c; break; }
                }
                using (EncoderParameters ep = new EncoderParameters(1))
                {
                ep.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.Quality, Quality);
    
                while (!_stop)
                {
                    DateTime next = DateTime.UtcNow.AddMilliseconds(IntervalMs);
                    try { Capture(jpeg, ep); }
                    catch (Exception ex) { LastError = ex.Message; }
                    while (!_stop && DateTime.UtcNow < next) Thread.Sleep(50);
                }
                }
            }
            catch (Exception ex) { LastError = ex.Message; }
        }

        private void Capture(ImageCodecInfo jpeg, EncoderParameters ep)
        {
            int x = GetSystemMetrics(SM_XVIRTUALSCREEN), y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            int w = GetSystemMetrics(SM_CXVIRTUALSCREEN), h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if (w <= 0 || h <= 0) return;
            double scale = Math.Min(1.0, (double)MaxWidth / w);
            int ow = Math.Max(1, (int)(w * scale)), oh = Math.Max(1, (int)(h * scale));

            using (Bitmap full = new Bitmap(w, h, PixelFormat.Format24bppRgb))
            {
                using (Graphics g = Graphics.FromImage(full))
                {
                    g.CopyFromScreen(x, y, 0, 0, new Size(w, h), CopyPixelOperation.SourceCopy);
                    DeskPilot.Private.Cover(g, x, y);
                }
                using (Bitmap small = new Bitmap(ow, oh, PixelFormat.Format24bppRgb))
                {
                    using (Graphics g = Graphics.FromImage(small))
                    {
                        g.InterpolationMode = InterpolationMode.HighQualityBilinear;
                        g.DrawImage(full, 0, 0, ow, oh);
                        POINT p;
                        if (GetCursorPos(out p))
                        {
                            // The screenshot API leaves the pointer out, so mark where it is.
                            float cx = (float)((p.X - x) * scale), cy = (float)((p.Y - y) * scale);
                            g.SmoothingMode = SmoothingMode.AntiAlias;
                            using (Brush fill = new SolidBrush(Color.FromArgb(110, 255, 64, 64)))
                            using (Pen ring = new Pen(Color.FromArgb(235, 255, 255, 255), 2.5f))
                            using (Pen ring2 = new Pen(Color.FromArgb(235, 220, 30, 30), 2f))
                            {
                                g.FillEllipse(fill, cx - 11, cy - 11, 22, 22);
                                g.DrawEllipse(ring, cx - 11, cy - 11, 22, 22);
                                g.DrawEllipse(ring2, cx - 13, cy - 13, 26, 26);
                            }
                        }
                    }
                    int n = _frames + 1;
                    string path = Path.Combine(_dir, n.ToString("00000") + ".jpg");
                    using (FileStream output = new FileStream(path, FileMode.CreateNew, FileAccess.Write))
                    {
                        if (jpeg != null) small.Save(output, jpeg, ep); else small.Save(output, ImageFormat.Jpeg);
                    }
                    Interlocked.Increment(ref _frames);
                }
            }
        }

        public void Dispose() { Stop(); }
    }
}

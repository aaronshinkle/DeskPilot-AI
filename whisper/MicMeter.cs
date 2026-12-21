// DeskPilot AI microphone level meter: reads the default microphone in shared mode (alongside
// the engine) and reports a 0..1 loudness level about 20 times a second. Audio is never stored.
using System;
using System.Runtime.InteropServices;
using System.Threading;

namespace DeskPilotSpeech
{
    public sealed class MicMeter : IDisposable
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct WAVEFORMATEX
        {
            public ushort wFormatTag;
            public ushort nChannels;
            public uint nSamplesPerSec;
            public uint nAvgBytesPerSec;
            public ushort nBlockAlign;
            public ushort wBitsPerSample;
            public ushort cbSize;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct WAVEHDR
        {
            public IntPtr lpData;
            public uint dwBufferLength;
            public uint dwBytesRecorded;
            public IntPtr dwUser;
            public uint dwFlags;
            public uint dwLoops;
            public IntPtr lpNext;
            public IntPtr reserved;
        }

        [DllImport("winmm.dll")] private static extern int waveInOpen(out IntPtr hwi, uint deviceId, ref WAVEFORMATEX fmt, IntPtr callback, IntPtr instance, uint flags);
        [DllImport("winmm.dll")] private static extern int waveInPrepareHeader(IntPtr hwi, IntPtr hdr, uint size);
        [DllImport("winmm.dll")] private static extern int waveInUnprepareHeader(IntPtr hwi, IntPtr hdr, uint size);
        [DllImport("winmm.dll")] private static extern int waveInAddBuffer(IntPtr hwi, IntPtr hdr, uint size);
        [DllImport("winmm.dll")] private static extern int waveInStart(IntPtr hwi);
        [DllImport("winmm.dll")] private static extern int waveInReset(IntPtr hwi);
        [DllImport("winmm.dll")] private static extern int waveInClose(IntPtr hwi);
        [DllImport("winmm.dll")] private static extern uint waveInGetNumDevs();

        private const uint WAVE_MAPPER = 0xFFFFFFFF;
        private const uint WHDR_DONE = 1;
        private const int BufferCount = 4;
        private const int SamplesPerBuffer = 800; // 50 ms at 16 kHz

        private readonly object _lock = new object();
        private IntPtr _hwi = IntPtr.Zero;
        private IntPtr[] _headers;
        private IntPtr[] _data;
        private Thread _thread;
        private volatile bool _running;
        private int _level1000;

        public string LastError;
        public bool IsRunning { get { return _running; } }

        // Latest loudness, 0 (silence) to 1 (very loud), on a -60..0 dBFS scale.
        public double Level { get { return Thread.VolatileRead(ref _level1000) / 1000.0; } }

        public bool Start()
        {
            lock (_lock)
            {
                if (_running) { return true; }
                if (_thread != null && _thread.IsAlive) { LastError = "Previous microphone session is still stopping."; return false; }
                try
                {
                    if (waveInGetNumDevs() == 0) { LastError = "No microphone found."; return false; }
                    WAVEFORMATEX fmt = new WAVEFORMATEX();
                    fmt.wFormatTag = 1; // PCM
                    fmt.nChannels = 1;
                    fmt.nSamplesPerSec = 16000;
                    fmt.wBitsPerSample = 16;
                    fmt.nBlockAlign = 2;
                    fmt.nAvgBytesPerSec = 32000;
                    fmt.cbSize = 0;
                    int rc = waveInOpen(out _hwi, WAVE_MAPPER, ref fmt, IntPtr.Zero, IntPtr.Zero, 0);
                    if (rc != 0) { LastError = "Microphone could not be opened (code " + rc + "). Check Windows microphone privacy settings."; _hwi = IntPtr.Zero; return false; }

                    uint hdrSize = (uint)Marshal.SizeOf(typeof(WAVEHDR));
                    _headers = new IntPtr[BufferCount];
                    _data = new IntPtr[BufferCount];
                    for (int i = 0; i < BufferCount; i++)
                    {
                        _data[i] = Marshal.AllocHGlobal(SamplesPerBuffer * 2);
                        WAVEHDR h = new WAVEHDR();
                        h.lpData = _data[i];
                        h.dwBufferLength = (uint)(SamplesPerBuffer * 2);
                        _headers[i] = Marshal.AllocHGlobal((int)hdrSize);
                        Marshal.StructureToPtr(h, _headers[i], false);
                        waveInPrepareHeader(_hwi, _headers[i], hdrSize);
                        waveInAddBuffer(_hwi, _headers[i], hdrSize);
                    }
                    waveInStart(_hwi);
                    _running = true;
                    _thread = new Thread(Loop);
                    _thread.IsBackground = true;
                    _thread.Start();
                    LastError = null;
                    return true;
                }
                catch (Exception ex)
                {
                    LastError = ex.GetBaseException().Message;
                    Cleanup();
                    return false;
                }
            }
        }

        private void Loop()
        {
            int flagsOffset = (int)Marshal.OffsetOf(typeof(WAVEHDR), "dwFlags");
            int recordedOffset = (int)Marshal.OffsetOf(typeof(WAVEHDR), "dwBytesRecorded");
            uint hdrSize = (uint)Marshal.SizeOf(typeof(WAVEHDR));
            short[] samples = new short[SamplesPerBuffer];
            int next = 0;
            while (_running)
            {
                IntPtr hdr = _headers[next];
                if ((Marshal.ReadInt32(hdr, flagsOffset) & WHDR_DONE) == 0)
                {
                    Thread.Sleep(10);
                    continue;
                }
                int bytes = Marshal.ReadInt32(hdr, recordedOffset);
                int count = Math.Min(bytes / 2, SamplesPerBuffer);
                if (count > 0)
                {
                    Marshal.Copy(_data[next], samples, 0, count);
                    double sum = 0;
                    for (int i = 0; i < count; i++) { double s = samples[i]; sum += s * s; }
                    double rms = Math.Sqrt(sum / count) / 32768.0;
                    double db = rms > 0 ? 20.0 * Math.Log10(rms) : -100.0;
                    double level = Math.Max(0.0, Math.Min(1.0, (db + 60.0) / 60.0));
                    Interlocked.Exchange(ref _level1000, (int)(level * 1000));
                }
                if (_running) { waveInAddBuffer(_hwi, hdr, hdrSize); }
                next = (next + 1) % BufferCount;
            }
        }

        public void Stop()
        {
            lock (_lock)
            {
                if (!_running && _hwi == IntPtr.Zero) { return; }
                _running = false;
                if (_hwi != IntPtr.Zero) { try { waveInReset(_hwi); } catch { } }
                if (_thread != null)
                {
                    if (!_thread.Join(1000))
                    {
                        // Do not free native buffers while the capture thread may still read them.
                        Interlocked.Exchange(ref _level1000, 0);
                        return;
                    }
                    _thread = null;
                }
                Cleanup();
                Interlocked.Exchange(ref _level1000, 0);
            }
        }

        private void Cleanup()
        {
            uint hdrSize = (uint)Marshal.SizeOf(typeof(WAVEHDR));
            if (_hwi != IntPtr.Zero)
            {
                try { waveInReset(_hwi); } catch { }
                if (_headers != null)
                {
                    foreach (IntPtr h in _headers) { if (h != IntPtr.Zero) { try { waveInUnprepareHeader(_hwi, h, hdrSize); } catch { } } }
                }
                try { waveInClose(_hwi); } catch { }
                _hwi = IntPtr.Zero;
            }
            if (_headers != null) { foreach (IntPtr h in _headers) { if (h != IntPtr.Zero) { Marshal.FreeHGlobal(h); } } _headers = null; }
            if (_data != null) { foreach (IntPtr d in _data) { if (d != IntPtr.Zero) { Marshal.FreeHGlobal(d); } } _data = null; }
        }

        public void Dispose() { Stop(); }
    }
}

// DeskPilot AI built-in speech: runs Parakeet (parakeet.cpp) or the bundled whisper.cpp server and a small relay that
// accepts OpenAI-style transcription requests from the engine (POST {base}/audio/transcriptions)
// and forwards them to the server that is in use. Everything stays on 127.0.0.1.
using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Threading;

namespace DeskPilotSpeech
{
    public sealed class SpeechHost : IDisposable
    {
        public const int WhisperPort = 18766;
        public const int RelayPort = 18767;

        private readonly string _dir;
        private Process _whisper;
        private HttpListener _listener;
        private readonly HttpClient _client = new HttpClient(
            new HttpClientHandler { UseProxy = false, AllowAutoRedirect = false });
        private volatile bool _disposed;
        private const int MaxUploadBytes = 32 * 1024 * 1024;
        private int _requests;

        public string LastError;
        public int Requests { get { return _requests; } }
        // When true, audio is accepted but not transcribed: the engine hears silence (pill Mute button).
        public volatile bool Muted;
        // The models that run on this PC. A change of Model takes effect at the next start.
        public const string SmallModel = "ggml-base-q5_1.bin", LargeModel = "ggml-large-v3-turbo-q5_0.bin", ParakeetModel = "tdt-0.6b-v2-q8_0.gguf";
        public volatile string Model = "small";
        private volatile string _running = "";
        // Set when Parakeet could not start and Whisper Small took over.
        public volatile string Notice;
        // Names the owner uses. What sounds much like one of them is written as it.
        public volatile string[] Names = new string[0];
        private string ParakeetDir { get { return Path.Combine(Path.GetDirectoryName(_dir.TrimEnd('\\', '/')), "parakeet"); } }
        public bool HasLarge { get { return File.Exists(Path.Combine(_dir, LargeModel)); } }
        public bool HasParakeet { get { return File.Exists(Path.Combine(ParakeetDir, ParakeetModel)) && File.Exists(Path.Combine(ParakeetDir, "parakeet-server.exe")); } }

        public SpeechHost(string whisperDir)
        {
            _dir = whisperDir;
            _client.Timeout = TimeSpan.FromSeconds(60);
        }

        public bool IsReady
        {
            get { return !_disposed && _listener != null && _listener.IsListening && OwnServerReady(); }
        }

        // Opens only the relay port (instant, no model load). Whisper itself starts on first use.
        public bool StartRelay()
        {
            try
            {
                if (_disposed) return false;
                if (_listener == null || !_listener.IsListening)
                {
                    _listener = new HttpListener();
                    _listener.Prefixes.Add("http://127.0.0.1:" + RelayPort + "/");
                    _listener.Start();
                    Thread t = new Thread(Loop);
                    t.IsBackground = true;
                    t.Start();
                }
                return true;
            }
            catch (Exception ex)
            {
                LastError = ex.GetBaseException().Message;
                return false;
            }
        }

        private readonly object _startLock = new object();

        public System.Threading.Tasks.Task<bool> BeginStartup(int timeoutMs)
        {
            return System.Threading.Tasks.Task.Factory.StartNew<bool>(
                delegate { return EnsureStarted(timeoutMs); }, CancellationToken.None,
                System.Threading.Tasks.TaskCreationOptions.None,
                System.Threading.Tasks.TaskScheduler.Default);
        }

        public bool EnsureStarted(int timeoutMs)
        {
            lock (_startLock) { return EnsureStartedCore(timeoutMs); }
        }

        private bool EnsureStartedCore(int timeoutMs)
        {
            try
            {
                if (_disposed || !StartRelay()) return false;
                string model = Model;
                Notice = null;
                if (model == "large" && !HasLarge) { LastError = "The Whisper Large model is not installed."; return false; }
                if (model == "parakeet" && !HasParakeet) { model = "small"; Notice = "Parakeet is not installed. Whisper Small is used."; }
                if (_whisper != null && !_whisper.HasExited && _running != model) StopWhisper();
                _running = model;
                if (_whisper == null || _whisper.HasExited)
                {
                    if (WhisperHealthy())
                    {
                        LastError = "Another server is using the local speech port.";
                        return false;
                    }
                    if (model != "parakeet" && !HasWhisper(model)) { LastError = "Whisper files are missing."; return false; }
                    if (_whisper != null) { _whisper.Dispose(); _whisper = null; }
                    _whisper = Launch(model == "parakeet" ? "parakeet-server.exe" : "whisper-server.exe");
                }
                bool triedCompat = false;
                Stopwatch sw = Stopwatch.StartNew();
                while (!OwnServerReady())
                {
                    if (_disposed) return false;
                    if (_running == "parakeet" && (_whisper.HasExited || sw.ElapsedMilliseconds > timeoutMs * 2 / 3) && HasWhisper("small"))
                    {
                        // For example a processor without the instructions it needs. Speaking still works.
                        StopWhisper();
                        _running = "small";
                        Notice = "Parakeet could not start on this PC. Whisper Small is used.";
                        _whisper = Launch("whisper-server.exe");
                        continue;
                    }
                    if (_whisper.HasExited)
                    {
                        if (triedCompat || !File.Exists(Path.Combine(_dir, "whisper-server-compat.exe")))
                        {
                            LastError = "Whisper exited during startup. Check the speech installation.";
                            return false;
                        }
                        triedCompat = true;
                        _whisper.Dispose();
                        _whisper = null;
                        _whisper = Launch("whisper-server-compat.exe");
                    }
                    if (sw.ElapsedMilliseconds > timeoutMs) { LastError = "Whisper did not start in time."; return false; }
                    Thread.Sleep(200);
                }
                LastError = null;
                return true;
            }
            catch (Exception ex)
            {
                LastError = ex.GetBaseException().Message;
                return false;
            }
        }

        private bool HasWhisper(string model)
        {
            return File.Exists(Path.Combine(_dir, "whisper-server.exe")) && File.Exists(Path.Combine(_dir, model == "large" ? LargeModel : SmallModel));
        }

        private Process Launch(string exeName)
        {
            bool parakeet = _running == "parakeet";
            string dir = parakeet ? ParakeetDir : _dir;
            ProcessStartInfo psi = new ProcessStartInfo();
            psi.FileName = Path.Combine(dir, exeName);
            // Relative model path: the server cannot open paths outside the Windows code page.
            psi.Arguments = "--host 127.0.0.1 --port " + WhisperPort + " --model " +
                (parakeet ? ParakeetModel : _running == "large" ? LargeModel + " --threads " + Math.Max(4, Math.Min(8, Environment.ProcessorCount)) : SmallModel);
            psi.WorkingDirectory = dir;
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            // Whisper exits when its input closes. Parakeet does not, so Windows ends it with DeskPilot AI.
            psi.RedirectStandardInput = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            Process p = new Process();
            p.StartInfo = psi;
            p.OutputDataReceived += delegate { };
            p.ErrorDataReceived += delegate { };
            p.Start();
            EndWithUs(p);
            p.BeginOutputReadLine();
            p.BeginErrorReadLine();
            return p;
        }

        [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private static extern IntPtr CreateJobObject(IntPtr security, string name);
        [System.Runtime.InteropServices.DllImport("kernel32.dll")]
        private static extern bool SetInformationJobObject(IntPtr job, int kind, IntPtr info, int size);
        [System.Runtime.InteropServices.DllImport("kernel32.dll")]
        private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
        private static readonly IntPtr Job = MakeJob();

        // A job that ends its programs when the last handle to it closes, which is when DeskPilot AI ends or crashes.
        private static IntPtr MakeJob()
        {
            IntPtr job = CreateJobObject(IntPtr.Zero, null);
            int size = IntPtr.Size == 8 ? 144 : 112;
            IntPtr info = System.Runtime.InteropServices.Marshal.AllocHGlobal(size);
            try
            {
                for (int i = 0; i < size; i++) System.Runtime.InteropServices.Marshal.WriteByte(info, i, 0);
                System.Runtime.InteropServices.Marshal.WriteInt32(info, 16, 0x2000);
                SetInformationJobObject(job, 9, info, size);
            }
            finally { System.Runtime.InteropServices.Marshal.FreeHGlobal(info); }
            return job;
        }

        private static void EndWithUs(Process p)
        {
            try { AssignProcessToJobObject(Job, p.Handle); } catch { }
        }

        private bool OwnServerReady()
        {
            Process server = _whisper;
            try { return !_disposed && server != null && !server.HasExited && WhisperHealthy() && !server.HasExited; }
            catch { return false; }
        }

        private bool WhisperHealthy()
        {
            try
            {
                HttpWebRequest req = (HttpWebRequest)WebRequest.Create("http://127.0.0.1:" + WhisperPort + "/health");
                req.Timeout = 1500;
                req.Proxy = null;
                req.AllowAutoRedirect = false;
                req.ReadWriteTimeout = 1500;
                using (HttpWebResponse resp = (HttpWebResponse)req.GetResponse())
                using (StreamReader r = new StreamReader(resp.GetResponseStream()))
                {
                    return r.ReadToEnd().Contains("ok");
                }
            }
            catch { return false; }
        }

        private void Loop()
        {
            while (_listener != null && _listener.IsListening)
            {
                HttpListenerContext ctx;
                try { ctx = _listener.GetContext(); }
                catch { return; }
                ThreadPool.QueueUserWorkItem(delegate { Handle(ctx); });
            }
        }

        private void Handle(HttpListenerContext ctx)
        {
            try
            {
                if (ctx.Request.HttpMethod != "POST")
                {
                    Reply(ctx, 200, "{\"status\":\"ok\"}");
                    return;
                }
                Interlocked.Increment(ref _requests);
                // What the PC plays, not the user: the microphone switch does not count, and it is not shown as heard.
                bool played = ctx.Request.Url.AbsolutePath.StartsWith("/pc/");
                if (Muted && !played) { while (ctx.Request.InputStream.Read(new byte[65536], 0, 65536) > 0) { } Reply(ctx, 200, "{\"text\":\"\"}"); return; }
                if (!OwnServerReady() && !EnsureStarted(20000))
                {
                    Reply(ctx, 503, "{\"error\":{\"message\":\"local speech server could not start\"}}");
                    return;
                }
                byte[] body;
                using (MemoryStream ms = new MemoryStream())
                {
                    byte[] chunk = new byte[65536];
                    int count;
                    while ((count = ctx.Request.InputStream.Read(chunk, 0, chunk.Length)) > 0)
                    {
                        if (ms.Length + count > MaxUploadBytes)
                        {
                            Reply(ctx, 413, "{}");
                            return;
                        }
                        ms.Write(chunk, 0, count);
                    }
                    body = ms.ToArray();
                }
                if (Muted && !played) { Reply(ctx, 200, "{\"text\":\"\"}"); return; }
                if (_running == "large") body = FitToClip(body, ctx.Request.ContentType);
                else if (_running == "parakeet") Louder(body);
                if (!OwnServerReady()) { Reply(ctx, 503, "{}"); return; }
                using (ByteArrayContent content = new ByteArrayContent(body))
                {
                    content.Headers.TryAddWithoutValidation("Content-Type", ctx.Request.ContentType);
                    using (HttpResponseMessage resp = _client.PostAsync("http://127.0.0.1:" + WhisperPort + (_running == "parakeet" ? "/v1/audio/transcriptions" : "/inference"), content).Result)
                    {
                        string answer = resp.Content.ReadAsStringAsync().Result;
                        Reply(ctx, (int)resp.StatusCode, resp.IsSuccessStatusCode ? FilterHeard(answer, played) : answer);
                    }
                }
            }
            catch (Exception ex)
            {
                LastError = ex.GetBaseException().Message;
                try { Reply(ctx, 502, "{\"error\":{\"message\":\"local speech server unavailable\"}}"); } catch { }
            }
        }

        // What was heard, for the console. Noise is queued with a leading '~'.
        public readonly System.Collections.Concurrent.ConcurrentQueue<string> Heard = new System.Collections.Concurrent.ConcurrentQueue<string>();

        // Whisper writes captions such as [BLANK_AUDIO] or a stock "Thank you." for noise.
        // Those must not reach the engine as commands.
        public static bool IsNoise(string text)
        {
            string s = System.Text.RegularExpressions.Regex.Replace(text ?? "", @"\[[^\]]*\]|\([^)]*\)|\*[^*]*\*", " ");
            s = System.Text.RegularExpressions.Regex.Replace(s.ToLowerInvariant(), @"[^\p{L}\p{N}]+", " ").Trim();
            return s.Length == 0 || s == "you" || s == "thank you" || s == "thanks for watching" || s == "thank you for watching" || s == "bye" ||
                s == "uh" || s == "um" || s == "hmm" || s == "mhm" || s == "mm hmm";
        }

        // A quiet microphone reaches a tenth of full level. Parakeet understood the owner better when the same
        // recordings were louder. Changes the samples of the WAV inside the form, at most ten times.
        public static void Louder(byte[] body)
        {
            int at = -1;
            for (int i = 0; i + 8 < body.Length && i < 4096; i++)
                if (body[i] == 'd' && body[i + 1] == 'a' && body[i + 2] == 't' && body[i + 3] == 'a' && i >= 36 && body[i - 36] == 'R' && body[i - 35] == 'I') { at = i + 8; break; }
            if (at < 0) return;
            int end = (int)Math.Min(body.Length, at + (long)BitConverter.ToUInt32(body, at - 4)), peak = 1;
            for (int i = at; i + 1 < end; i += 2) peak = Math.Max(peak, Math.Abs((int)BitConverter.ToInt16(body, i)));
            double gain = Math.Min(10, 22000.0 / peak);
            if (gain <= 1) return;
            for (int i = at; i + 1 < end; i += 2)
            {
                short v = (short)(BitConverter.ToInt16(body, i) * gain);
                body[i] = (byte)v; body[i + 1] = (byte)(v >> 8);
            }
        }

        // Whisper always works on 30 s of sound. The large model is several times faster when it is told how
        // much there is (50 units a second), and its slow second attempts add nothing for short commands.
        public static byte[] FitToClip(byte[] body, string contentType)
        {
            System.Text.RegularExpressions.Match m = System.Text.RegularExpressions.Regex.Match(contentType ?? "", "boundary=\"?([^\";]+)");
            if (!m.Success) return body;
            int units = (int)Math.Ceiling(body.Length / 32000.0 * 50) + 64;
            units = Math.Max(256, Math.Min(1500, (units + 63) / 64 * 64));
            string part = "--" + m.Groups[1].Value + "\r\nContent-Disposition: form-data; name=\"";
            byte[] head = System.Text.Encoding.ASCII.GetBytes(part + "audio_ctx\"\r\n\r\n" + units + "\r\n" + part + "temperature_inc\"\r\n\r\n0\r\n");
            byte[] all = new byte[head.Length + body.Length];
            Buffer.BlockCopy(head, 0, all, 0, head.Length);
            Buffer.BlockCopy(body, 0, all, head.Length, body.Length);
            return all;
        }

        // The large model can loop on a short clip: "Drudge Report. Drudge Report. Drudge Rep".
        public static string Once(string text)
        {
            System.Text.RegularExpressions.Match m = System.Text.RegularExpressions.Regex.Match(text,
                @"^\s*(.{8,}?)[.!?,]*(?:\s+\1[.!?,]*)+(?:\s+(?<rest>.*?))?\s*$",
                System.Text.RegularExpressions.RegexOptions.IgnoreCase);
            if (!m.Success) return text;
            string once = m.Groups[1].Value, rest = m.Groups["rest"].Value.TrimEnd('.', '!', '?', ',', ' ');
            return once.StartsWith(rest, StringComparison.OrdinalIgnoreCase) ? once : text;
        }

        private string FilterHeard(string json, bool played = false)
        {
            System.Text.RegularExpressions.Match m = System.Text.RegularExpressions.Regex.Match(json, "\"text\"\\s*:\\s*\"((?:\\\\.|[^\"\\\\])*)\"");
            if (!m.Success) return json;
            if (_running == "large")
            {
                string once = Once(m.Groups[1].Value.Replace("\\n", " "));
                json = "{\"text\":\"" + once + "\"}";
                m = System.Text.RegularExpressions.Regex.Match(json, "\"text\"\\s*:\\s*\"((?:\\\\.|[^\"\\\\])*)\"");
                if (!m.Success) return json;
            }
            string text;
            try { text = System.Text.RegularExpressions.Regex.Unescape(m.Groups[1].Value.Replace("\\/", "/")).Trim(); }
            catch (ArgumentException) { return json; }
            bool noise = IsNoise(text);
            if (played) return noise ? "{\"text\":\"\"}" : json;
            string right = noise ? text : DeskPilot.Names.Fix(text, Names);
            if (right != text && Heard.Count < 200) Heard.Enqueue("=" + text);
            if (Heard.Count < 200) Heard.Enqueue((noise ? "~" : "") + right);
            return noise ? "{\"text\":\"\"}" : right != text ? "{\"text\":" + new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(right) + "}" : json;
        }
        private static void Reply(HttpListenerContext ctx, int code, string text)
        {
            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(text);
            ctx.Response.StatusCode = code;
            ctx.Response.ContentType = "application/json";
            ctx.Response.ContentLength64 = bytes.Length;
            ctx.Response.OutputStream.Write(bytes, 0, bytes.Length);
            ctx.Response.OutputStream.Close();
        }

        public void Dispose()
        {
            _disposed = true;
            lock (_startLock) { DisposeCore(); }
        }

        private void DisposeCore()
        {
            try { if (_listener != null) { _listener.Stop(); _listener.Close(); } } catch { }
            _listener = null;
            StopWhisper();
            try { _client.Dispose(); } catch { }
        }

        private void StopWhisper()
        {
            try
            {
                if (_whisper != null && !_whisper.HasExited)
                {
                    _whisper.StandardInput.Close();
                    if (_running == "parakeet" || !_whisper.WaitForExit(3000)) { _whisper.Kill(); _whisper.WaitForExit(3000); }
                }
            }
            catch { }
            if (_whisper != null) _whisper.Dispose();
            _whisper = null;
        }
    }
}

// DeskPilot AI built-in speech: runs the bundled whisper.cpp server and a small relay that
// accepts OpenAI-style transcription requests from the engine (POST {base}/audio/transcriptions)
// and forwards them to whisper's /inference route. Everything stays on 127.0.0.1.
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
        // Two local models. The large one is more accurate and slower; it takes effect at the next start.
        public const string SmallModel = "ggml-base-q5_1.bin", LargeModel = "ggml-large-v3-turbo-q5_0.bin";
        public volatile bool Large;
        private volatile bool _largeRunning;
        public bool HasLarge { get { return File.Exists(Path.Combine(_dir, LargeModel)); } }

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
                bool large = Large;
                if (large && !HasLarge) { LastError = "The large speech model is not installed."; return false; }
                if (_whisper != null && !_whisper.HasExited && _largeRunning != large) StopWhisper();
                _largeRunning = large;
                if (_whisper == null || _whisper.HasExited)
                {
                    if (WhisperHealthy())
                    {
                        LastError = "Another server is using the local Whisper port.";
                        return false;
                    }
                    string exe = Path.Combine(_dir, "whisper-server.exe");
                    string model = Path.Combine(_dir, large ? LargeModel : SmallModel);
                    if (!File.Exists(exe) || !File.Exists(model)) { LastError = "Whisper files are missing."; return false; }
                    if (_whisper != null) { _whisper.Dispose(); _whisper = null; }
                    _whisper = Launch("whisper-server.exe");
                }
                bool triedCompat = false;
                Stopwatch sw = Stopwatch.StartNew();
                while (!OwnServerReady())
                {
                    if (_disposed) return false;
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

        private Process Launch(string exeName)
        {
            ProcessStartInfo psi = new ProcessStartInfo();
            psi.FileName = Path.Combine(_dir, exeName);
            // Relative model path: the server cannot open paths outside the Windows code page.
            psi.Arguments = "--host 127.0.0.1 --port " + WhisperPort + " --model " +
                (_largeRunning ? LargeModel + " --threads " + Math.Max(4, Math.Min(8, Environment.ProcessorCount)) : SmallModel);
            psi.WorkingDirectory = _dir;
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            // The server exits when its input closes, so it never outlives DeskPilot AI.
            psi.RedirectStandardInput = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            Process p = new Process();
            p.StartInfo = psi;
            p.OutputDataReceived += delegate { };
            p.ErrorDataReceived += delegate { };
            p.Start();
            p.BeginOutputReadLine();
            p.BeginErrorReadLine();
            return p;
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
                if (Muted) { while (ctx.Request.InputStream.Read(new byte[65536], 0, 65536) > 0) { } Reply(ctx, 200, "{\"text\":\"\"}"); return; }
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
                if (Muted) { Reply(ctx, 200, "{\"text\":\"\"}"); return; }
                if (_largeRunning) body = FitToClip(body, ctx.Request.ContentType);
                if (!OwnServerReady()) { Reply(ctx, 503, "{}"); return; }
                using (ByteArrayContent content = new ByteArrayContent(body))
                {
                    content.Headers.TryAddWithoutValidation("Content-Type", ctx.Request.ContentType);
                    using (HttpResponseMessage resp = _client.PostAsync("http://127.0.0.1:" + WhisperPort + "/inference", content).Result)
                    {
                        string answer = resp.Content.ReadAsStringAsync().Result;
                        Reply(ctx, (int)resp.StatusCode, resp.IsSuccessStatusCode ? FilterHeard(answer) : answer);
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
            return s.Length == 0 || s == "you" || s == "thank you" || s == "thanks for watching" || s == "thank you for watching" || s == "bye";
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

        private string FilterHeard(string json)
        {
            System.Text.RegularExpressions.Match m = System.Text.RegularExpressions.Regex.Match(json, "\"text\"\\s*:\\s*\"((?:\\\\.|[^\"\\\\])*)\"");
            if (!m.Success) return json;
            if (_largeRunning)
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
            if (Heard.Count < 200) Heard.Enqueue((noise ? "~" : "") + text);
            return noise ? "{\"text\":\"\"}" : json;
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
                    if (!_whisper.WaitForExit(3000)) { _whisper.Kill(); }
                }
            }
            catch { }
            if (_whisper != null) _whisper.Dispose();
            _whisper = null;
        }
    }
}

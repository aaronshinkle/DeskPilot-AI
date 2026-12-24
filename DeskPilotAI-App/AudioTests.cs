using System;
using System.IO;
using System.Net.Http;
using System.Speech.Synthesis;
using System.Speech.AudioFormat;
using DeskPilotSpeech;
class AudioTests {
 static void Main(string[] args){
    using(var host=new SpeechHost(args[0]))
    using(var synth=new SpeechSynthesizer())
    using(var wav=new MemoryStream())
    using(var client=new HttpClient(new HttpClientHandler{UseProxy=false,AllowAutoRedirect=false})){
        host.Model=args.Length>1?args[1]:"small";
        if(!host.EnsureStarted(25000))throw new Exception("Local Whisper unavailable or in use");
        Console.WriteLine(host.Model+(host.Notice==null?"":" "+host.Notice));
        for(int i=2;i<args.Length;i++){
            using(var form=new MultipartFormDataContent()){
                form.Add(new StringContent("whisper-1"),"model");form.Add(new StringContent("true"),"stream");
                var file=new ByteArrayContent(File.ReadAllBytes(args[i]));file.Headers.TryAddWithoutValidation("Content-Type","audio/wav");form.Add(file,"file","audio.wav");
                var watch=System.Diagnostics.Stopwatch.StartNew();
                Console.WriteLine(Path.GetFileName(args[i])+" "+client.PostAsync("http://127.0.0.1:18767/v1/audio/transcriptions",form).Result.Content.ReadAsStringAsync().Result.Trim()+" "+watch.ElapsedMilliseconds+" ms");
            }
        }
        if(args.Length>2)return;
        synth.SetOutputToAudioStream(wav,new SpeechAudioFormatInfo(16000,AudioBitsPerSample.Sixteen,AudioChannel.Mono));
        synth.Speak("Open the calculator and add five plus seven.");
        synth.SetOutputToNull();
        foreach(bool muted in new[]{false,true}){
            host.Muted=muted;
            var bytes=new System.Collections.Generic.List<byte>();
            var boundary=Guid.NewGuid().ToString("N");
            bytes.AddRange(System.Text.Encoding.ASCII.GetBytes("--"+boundary+"\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-1\r\n--"+boundary+"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"));
            using(var header=new MemoryStream())
            using(var writer=new BinaryWriter(header)){
                writer.Write("RIFF".ToCharArray());writer.Write((int)wav.Length+36);writer.Write("WAVEfmt ".ToCharArray());
                writer.Write(16);writer.Write((short)1);writer.Write((short)1);writer.Write(16000);writer.Write(32000);
                writer.Write((short)2);writer.Write((short)16);writer.Write("data".ToCharArray());writer.Write((int)wav.Length);
                bytes.AddRange(header.ToArray());
            }
            bytes.AddRange(wav.ToArray());
            bytes.AddRange(System.Text.Encoding.ASCII.GetBytes("\r\n--"+boundary+"--\r\n"));
            using(var form=new ByteArrayContent(bytes.ToArray())){
                form.Headers.TryAddWithoutValidation("Content-Type","multipart/form-data; boundary="+boundary);
                var clock=System.Diagnostics.Stopwatch.StartNew();
                using(var resp=client.PostAsync("http://127.0.0.1:18767/v1/audio/transcriptions",form).Result){
                    if(!resp.IsSuccessStatusCode)Console.WriteLine(resp.Content.ReadAsStringAsync().Result.Substring(0,Math.Min(150,resp.Content.ReadAsStringAsync().Result.Length)));
                    var answer=resp.EnsureSuccessStatusCode().Content.ReadAsStringAsync().Result;
                    if(muted?answer!="{\"text\":\"\"}":!answer.ToLowerInvariant().Contains("calculator"))throw new Exception("Unexpected transcription");
                    Console.WriteLine("PASS synthesized audio to local speech. Model="+host.Model+" Muted="+muted+" "+clock.ElapsedMilliseconds+" ms "+answer);
                }
            }
        }
    }
 }
}

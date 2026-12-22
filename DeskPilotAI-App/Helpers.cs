// Helpers carried over unchanged from the v0.6.7 script: text cleaning, recording search, safe file writes and the TOML editor.
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
namespace DeskPilot
{
    public sealed class FileScanResult
    {
        public string Directory;
        public bool DirectoryMissing;
        public bool Found;
        public string FullPath;
        public string Name;
        public long Length;
        public DateTime LastWriteTime;
        public int FileCount;
        public string ErrorMessage;
    }

    public static class TextUtil
    {
        private static readonly Regex Ansi = new Regex(
            @"\x1B\][^\x07\x1B]*(?:\x07|\x1B\\)|\x1B(?:[@-Z\\-_]|\[[0-?]*[ -/]*[@-~])",
            RegexOptions.Compiled);

        private static readonly Regex Controls = new Regex(
            @"[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]",
            RegexOptions.Compiled);

        public static string CleanLine(string s)
        {
            if (string.IsNullOrEmpty(s)) return string.Empty;
            string t = Ansi.Replace(s, string.Empty);
            int cr = t.LastIndexOf('\r');
            while (cr >= 0)
            {
                string tail = t.Substring(cr + 1);
                if (tail.Length > 0) { t = tail; break; }
                t = t.Substring(0, cr);
                cr = t.LastIndexOf('\r');
            }
            return Controls.Replace(t, string.Empty);
        }

        public static string CleanBlock(string s)
        {
            if (string.IsNullOrEmpty(s)) return string.Empty;
            return Controls.Replace(Ansi.Replace(s, string.Empty), string.Empty);
        }
    }
    public sealed class LatestFileScanner
    {
        private readonly ConcurrentQueue<FileScanResult> _results;
        private int _inFlight;

        public LatestFileScanner(ConcurrentQueue<FileScanResult> results)
        {
            _results = results;
        }

        public bool ScanIfIdle(string directory, string[] extensions, int maxDepth)
        {
            if (Interlocked.CompareExchange(ref _inFlight, 1, 0) != 0) return false;

            string dir = directory;
            string[] exts = (extensions == null) ? new string[0] : (string[])extensions.Clone();
            int depth = maxDepth;

            ThreadPool.QueueUserWorkItem(delegate
            {
                FileScanResult r = null;
                try
                {
                    r = Scan(dir, exts, depth);
                }
                catch (Exception ex)
                {
                    r = new FileScanResult();
                    r.Directory = dir;
                    r.ErrorMessage = ex.Message;
                }
                finally
                {
                    Interlocked.Exchange(ref _inFlight, 0);
                    if (r != null) _results.Enqueue(r);
                }
            });
            return true;
        }

        public static FileScanResult Scan(string directory, string[] extensions, int maxDepth)
        {
            FileScanResult r = new FileScanResult();
            r.Directory = directory;
            if (string.IsNullOrEmpty(directory) || !System.IO.Directory.Exists(directory))
            {
                r.DirectoryMissing = true;
                return r;
            }

            Dictionary<string, bool> extSet = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
            if (extensions != null)
            {
                foreach (string e in extensions)
                {
                    if (string.IsNullOrEmpty(e)) continue;
                    extSet[e.StartsWith(".") ? e : "." + e] = true;
                }
            }

            Stack<KeyValuePair<string, int>> stack = new Stack<KeyValuePair<string, int>>();
            stack.Push(new KeyValuePair<string, int>(directory, 0));
            FileInfo best = null;
            int count = 0;

            while (stack.Count > 0)
            {
                KeyValuePair<string, int> cur = stack.Pop();
                string[] files;
                try { files = System.IO.Directory.GetFiles(cur.Key); } catch { continue; }

                foreach (string f in files)
                {
                    string ext = Path.GetExtension(f);
                    if (extSet.Count > 0 && (string.IsNullOrEmpty(ext) || !extSet.ContainsKey(ext))) continue;
                    FileInfo fi;
                    try
                    {
                        fi = new FileInfo(f);
                        if ((fi.Attributes & (FileAttributes.Hidden | FileAttributes.System)) != 0) continue;
                    }
                    catch { continue; }
                    count++;
                    if (best == null || fi.LastWriteTimeUtc > best.LastWriteTimeUtc) best = fi;
                }

                if (cur.Value < maxDepth)
                {
                    string[] dirs;
                    try { dirs = System.IO.Directory.GetDirectories(cur.Key); } catch { continue; }
                    foreach (string d in dirs)
                    {
                        try
                        {
                            if ((File.GetAttributes(d) & FileAttributes.ReparsePoint) != 0) continue;
                        }
                        catch { continue; }
                        stack.Push(new KeyValuePair<string, int>(d, cur.Value + 1));
                    }
                }
            }

            r.FileCount = count;
            if (best != null)
            {
                r.FullPath = best.FullName;
                r.Name = best.Name;
                try
                {
                    best.Refresh();
                    r.Length = best.Length;
                    r.LastWriteTime = best.LastWriteTime;
                    r.Found = true;
                }
                catch
                {
                    // File vanished mid-scan: report not found instead of a bogus entry.
                    r.Found = false;
                    r.Length = -1;
                }
            }
            return r;
        }
    }

    /// <summary>
    public static class AtomicFile
    {
        /// <summary>Write to a temp file in the same folder, flush to disk, then File.Replace.</summary>
        public static void WriteAllBytes(string path, byte[] bytes)
        {
            string full = Path.GetFullPath(path);
            string dir = Path.GetDirectoryName(full);
            if (!string.IsNullOrEmpty(dir) && !System.IO.Directory.Exists(dir))
            {
                System.IO.Directory.CreateDirectory(dir);
            }

            string tmp = Path.Combine(dir, Path.GetFileName(full) + ".tmp-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                using (FileStream fs = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                {
                    fs.Write(bytes, 0, bytes.Length);
                    fs.Flush(true);
                }

                if (File.Exists(full))
                {
                    try
                    {
                        File.Replace(tmp, full, null, true);
                    }
                    catch (IOException)
                    {
                        File.Copy(tmp, full, true);
                    }
                    catch (PlatformNotSupportedException)
                    {
                        File.Copy(tmp, full, true);
                    }
                }
                else
                {
                    File.Move(tmp, full);
                }
            }
            finally
            {
                try { if (File.Exists(tmp)) File.Delete(tmp); } catch { }
            }
        }
    }

    public sealed class TextFileContent
    {
        public string Text;
        public string EncodingKind;
        public byte[] OriginalBytes;
    }

    public static class TextFileCodec
    {
        public static TextFileContent Read(string path)
        {
            return Decode(File.ReadAllBytes(path));
        }

        public static TextFileContent Decode(byte[] bytes)
        {
            TextFileContent r = new TextFileContent();
            r.OriginalBytes = bytes ?? new byte[0];
            byte[] b = r.OriginalBytes;

            if (b.Length >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF)
            {
                r.EncodingKind = "utf8bom";
                r.Text = new UTF8Encoding(false, false).GetString(b, 3, b.Length - 3);
                return r;
            }
            if (b.Length >= 2 && b[0] == 0xFF && b[1] == 0xFE)
            {
                r.EncodingKind = "utf16le";
                r.Text = Encoding.Unicode.GetString(b, 2, b.Length - 2);
                return r;
            }
            if (b.Length >= 2 && b[0] == 0xFE && b[1] == 0xFF)
            {
                r.EncodingKind = "utf16be";
                r.Text = Encoding.BigEndianUnicode.GetString(b, 2, b.Length - 2);
                return r;
            }
            try
            {
                r.Text = new UTF8Encoding(false, true).GetString(b);
                r.EncodingKind = "utf8";
            }
            catch (DecoderFallbackException)
            {
                // Latin-1 maps every byte 1:1, so untouched content survives a rewrite byte-for-byte.
                r.Text = Encoding.GetEncoding(28591).GetString(b);
                r.EncodingKind = "latin1";
            }
            return r;
        }

        public static byte[] Encode(string text, string kind)
        {
            string t = text ?? string.Empty;
            switch (kind)
            {
                case "utf8bom":
                    return Prefix(new byte[] { 0xEF, 0xBB, 0xBF }, new UTF8Encoding(false).GetBytes(t));
                case "utf16le":
                    return Prefix(new byte[] { 0xFF, 0xFE }, Encoding.Unicode.GetBytes(t));
                case "utf16be":
                    return Prefix(new byte[] { 0xFE, 0xFF }, Encoding.BigEndianUnicode.GetBytes(t));
                case "latin1":
                    return Encoding.GetEncoding(28591).GetBytes(t);
                default:
                    return new UTF8Encoding(false).GetBytes(t);
            }
        }

        public static bool RoundTrips(TextFileContent c)
        {
            if (c == null || c.OriginalBytes == null) return true;
            byte[] again = Encode(c.Text, c.EncodingKind);
            if (again.Length != c.OriginalBytes.Length) return false;
            for (int i = 0; i < again.Length; i++)
            {
                if (again[i] != c.OriginalBytes[i]) return false;
            }
            return true;
        }

        private static byte[] Prefix(byte[] head, byte[] body)
        {
            byte[] all = new byte[head.Length + body.Length];
            Buffer.BlockCopy(head, 0, all, 0, head.Length);
            Buffer.BlockCopy(body, 0, all, head.Length, body.Length);
            return all;
        }
    }

    public sealed class TomlEditResult
    {
        public bool Success;
        public string Message;
        public string Path;

        public TomlEditResult(bool success, string message, string path)
        {
            Success = success;
            Message = message;
            Path = path;
        }

        public override string ToString()
        {
            return (Success ? "OK: " : "FAILED: ") + Message;
        }
    }

    public sealed class TomlEntry
    {
        public string FullPath;
        public string TablePath;
        public string RelKey;
        public int Line;
        public int EndLine;
        public int ValueStart;
        public int ValueEnd;
        public bool MultiLine;
        public bool InArrayTable;
        public bool InsideInline;
        public bool IsInlineTable;
        public int InlineOpen;
        public int InlineClose;
        public string Raw;
    }

    public sealed class TomlTable
    {
        public string Path;
        public int HeaderLine;
        public bool IsArray;
        public int LastContentLine;
    }

    /// <summary>
    /// Minimal line-preserving TOML editor. It understands tables, arrays of tables,
    /// dotted keys, quoted keys, inline tables, multi-line strings/arrays and comments,
    /// and only ever rewrites the exact value span of the key being changed (or inserts
    /// one new line). Every other byte, comment and line ending is kept as-is.
    /// </summary>
    public sealed class TomlEditor
    {
        private enum StrState { None, Basic, Literal, MultiBasic, MultiLiteral }

        // Key segments the GUI must never write (environment / credential settings).
        private static readonly Regex ProtectedSegment = new Regex(
            @"^(?:env|.*api[_-]?key.*|.*secret.*|.*token.*|.*password.*|.*credential.*)$",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        public static bool IsProtectedPath(string fullPath)
        {
            foreach (string seg in SplitPath(fullPath ?? string.Empty))
            {
                if (ProtectedSegment.IsMatch(Unquote(seg))) return true;
            }
            return false;
        }

        private readonly List<string> _content = new List<string>();
        private readonly List<string> _term = new List<string>();
        private readonly List<TomlEntry> _entries = new List<TomlEntry>();
        private readonly List<TomlTable> _tables = new List<TomlTable>();
        private readonly List<string> _warnings = new List<string>();
        private string _newline = "\r\n";
        private int _rootLastContentLine = -1;
        private int _firstHeaderLine = -1;
        private int _changeCount;

        private TomlEditor()
        {
        }

        public static TomlEditor Parse(string text)
        {
            TomlEditor ed = new TomlEditor();
            ed.Load(text ?? string.Empty);
            return ed;
        }

        public string NewLine { get { return _newline; } }
        public int LineCount { get { return _content.Count; } }
        public int ChangeCount { get { return _changeCount; } }
        public string[] Warnings { get { return _warnings.ToArray(); } }
        public TomlEntry[] Entries { get { return _entries.ToArray(); } }
        public TomlTable[] Tables { get { return _tables.ToArray(); } }

        public string ToText()
        {
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < _content.Count; i++)
            {
                sb.Append(_content[i]);
                sb.Append(_term[i]);
            }
            return sb.ToString();
        }

        // ------------------------------------------------------------------ reading

        public TomlEntry FindEntry(string fullPath)
        {
            string p = NormalizePathText(fullPath);
            if (p == null) return null;
            foreach (TomlEntry e in _entries)
            {
                if (!e.InArrayTable && string.Equals(e.FullPath, p, StringComparison.Ordinal)) return e;
            }
            return null;
        }

        public string GetRaw(string fullPath)
        {
            TomlEntry e = FindEntry(fullPath);
            return (e == null) ? null : e.Raw;
        }

        public string GetString(string fullPath)
        {
            string raw = GetRaw(fullPath);
            return (raw == null) ? null : DecodeScalar(raw);
        }

        public bool HasTable(string path)
        {
            string p = NormalizePathText(path);
            return p != null && FindTable(p) != null;
        }

        /// <summary>Full path of the best match for a key name anywhere in the file, or null.</summary>
        public string FindKeyByName(string name)
        {
            TomlEntry best = null;
            int bestRank = int.MaxValue;
            foreach (TomlEntry e in _entries)
            {
                if (e.InArrayTable) continue;
                string[] segs = SplitPath(e.FullPath);
                if (segs.Length == 0 || !string.Equals(segs[segs.Length - 1], name, StringComparison.Ordinal)) continue;
                int rank;
                if (segs.Length == 1) rank = 0;
                else if (segs[0] != "providers" && segs[0] != "routing") rank = 1;
                else rank = 2;
                if (e.InsideInline) rank += 3;
                if (rank < bestRank)
                {
                    best = e;
                    bestRank = rank;
                }
            }
            return (best == null) ? null : best.FullPath;
        }

        /// <summary>Names X of provider sections: [providers.X], providers.X = {..} or providers.X.key = ..</summary>
        public string[] GetProviderNames()
        {
            List<string> names = new List<string>();
            foreach (TomlTable t in _tables)
            {
                if (t.IsArray) continue;
                string[] segs = SplitPath(t.Path);
                if (segs.Length >= 2 && segs[0] == "providers") AddUnique(names, Unquote(segs[1]));
            }
            foreach (TomlEntry e in _entries)
            {
                if (e.InArrayTable) continue;
                string[] segs = SplitPath(e.FullPath);
                if (segs.Length >= 3 && segs[0] == "providers") AddUnique(names, Unquote(segs[1]));
                else if (segs.Length == 2 && segs[0] == "providers" && e.IsInlineTable) AddUnique(names, Unquote(segs[1]));
            }
            return names.ToArray();
        }

        // ------------------------------------------------------------------ writing

        public TomlEditResult SetString(string tableHint, string relKey, string value)
        {
            if (value == null) value = string.Empty;
            return SetCore(tableHint, relKey, FormatBasicString(value), value);
        }

        public TomlEditResult SetInteger(string tableHint, string relKey, long value)
        {
            return SetCore(tableHint, relKey, value.ToString(System.Globalization.CultureInfo.InvariantCulture), null);
        }

        public TomlEditResult SetBoolean(string tableHint, string relKey, bool value)
        {
            return SetCore(tableHint, relKey, value ? "true" : "false", null);
        }

        private TomlEditResult SetCore(string tableHint, string relKey, string literal, string stringValue)
        {
            string hint = NormalizePathText(tableHint ?? string.Empty);
            string rel = NormalizePathText(relKey ?? string.Empty);
            if (hint == null) return new TomlEditResult(false, "Invalid table name: " + tableHint, tableHint);
            if (string.IsNullOrEmpty(rel)) return new TomlEditResult(false, "Invalid key: " + relKey, relKey);
            string full = CombinePath(hint, rel);
            if (IsProtectedPath(full))
            {
                return new TomlEditResult(false, full + " looks like an environment or API-key setting; the GUI never edits those.", full);
            }

            TomlEntry existing = FindEntry(full);
            if (existing != null)
            {
                if (existing.MultiLine) return new TomlEditResult(false, full + " spans several lines; edit it manually.", full);
                if (existing.IsInlineTable) return new TomlEditResult(false, full + " is a table, not a value.", full);
                string lit = (stringValue != null) ? FormatStringLike(existing.Raw, stringValue) : literal;
                string before = existing.Raw;
                if (string.Equals(before, lit, StringComparison.Ordinal))
                {
                    return new TomlEditResult(true, full + " already " + lit, full);
                }
                ReplaceValue(existing, lit);
                return new TomlEditResult(true, "updated " + full + ": " + Shorten(before) + " -> " + lit, full);
            }

            string[] segs = SplitPath(full);
            int minLen = (hint.Length == 0) ? 0 : SplitPath(hint).Length;
            for (int k = segs.Length - 1; k >= minLen; k--)
            {
                string rest = string.Join(".", segs, k, segs.Length - k);
                if (k == 0)
                {
                    InsertAtRoot(rest, literal);
                    return new TomlEditResult(true, "added top-level " + rest + " = " + literal, full);
                }

                string prefix = string.Join(".", segs, 0, k);
                if (HasArrayTable(prefix))
                {
                    return new TomlEditResult(false, "[[" + prefix + "]] is an array of tables; not edited.", full);
                }

                TomlTable t = FindTable(prefix);
                if (t != null)
                {
                    InsertIntoTable(t, rest, literal);
                    return new TomlEditResult(true, "added " + rest + " = " + literal + " to [" + prefix + "]", full);
                }

                TomlEntry container = FindEntry(prefix);
                if (container != null)
                {
                    if (container.IsInlineTable && !container.MultiLine)
                    {
                        InsertIntoInline(container, rest, literal);
                        return new TomlEditResult(true, "added " + rest + " = " + literal + " inside inline table " + prefix, full);
                    }
                    return new TomlEditResult(false, prefix + " is a value, not a table; not edited.", full);
                }

                TomlEntry sibling = FindLastDottedSibling(prefix);
                if (sibling != null)
                {
                    string relToTable = (sibling.TablePath.Length == 0) ? full : full.Substring(sibling.TablePath.Length + 1);
                    InsertLine(sibling.EndLine + 1, LeadingWhitespace(_content[sibling.Line]) + relToTable + " = " + literal);
                    Reparse();
                    return new TomlEditResult(true, "added " + relToTable + " = " + literal + " next to " + sibling.FullPath, full);
                }
            }

            // Ancestors shorter than the table hint were not inspected above. If one of them is an
            // inline table, a scalar or an array of tables, appending [hint] would produce invalid TOML.
            for (int a = 1; a < minLen && a < segs.Length; a++)
            {
                string anc = string.Join(".", segs, 0, a);
                if (HasArrayTable(anc))
                {
                    return new TomlEditResult(false, "[[" + anc + "]] is an array of tables; not edited.", full);
                }
                TomlEntry ancEntry = FindEntry(anc);
                if (ancEntry != null)
                {
                    return new TomlEditResult(false, anc + " is an inline table or value and cannot be extended with [" + hint + "].", full);
                }
            }

            AppendTable(hint, rel, literal);
            return new TomlEditResult(true, "created [" + hint + "] with " + rel + " = " + literal, full);
        }

        private void ReplaceValue(TomlEntry e, string literal)
        {
            string s = _content[e.Line];
            string updated = s.Substring(0, e.ValueStart) + literal + s.Substring(e.ValueEnd);
            if (!string.Equals(updated, s, StringComparison.Ordinal))
            {
                _content[e.Line] = updated;
                _changeCount++;
            }
            Reparse();
        }

        private void InsertLine(int index, string text)
        {
            if (index < 0) index = 0;
            if (index > _content.Count) index = _content.Count;
            if (index > 0 && _term[index - 1].Length == 0)
            {
                // The previous line was the last line and had no line ending.
                _term[index - 1] = _newline;
                _content.Insert(index, text);
                _term.Insert(index, string.Empty);
            }
            else
            {
                _content.Insert(index, text);
                _term.Insert(index, _newline);
            }
            _changeCount++;
        }

        private void InsertIntoTable(TomlTable t, string rel, string literal)
        {
            TomlEntry last = null;
            foreach (TomlEntry e in _entries)
            {
                if (e.InsideInline || e.InArrayTable) continue;
                if (!string.Equals(e.TablePath, t.Path, StringComparison.Ordinal)) continue;
                if (e.Line <= t.HeaderLine || e.Line > t.LastContentLine) continue;
                if (last == null || e.Line > last.Line) last = e;
            }
            string indent = (last != null) ? LeadingWhitespace(_content[last.Line]) : string.Empty;
            InsertLine(t.LastContentLine + 1, indent + rel + " = " + literal);
            Reparse();
        }

        private void InsertIntoInline(TomlEntry parent, string rel, string literal)
        {
            string s = _content[parent.Line];
            int open = parent.InlineOpen;
            int close = parent.InlineClose;
            string inner = s.Substring(open + 1, close - open - 1);
            string updated;
            if (inner.Trim().Length == 0)
            {
                updated = s.Substring(0, open + 1) + " " + rel + " = " + literal + " " + s.Substring(close);
            }
            else
            {
                int k = close - 1;
                while (k > open && (s[k] == ' ' || s[k] == '\t')) k--;
                string sep = (s[k] == ',') ? " " : ", ";
                updated = s.Substring(0, k + 1) + sep + rel + " = " + literal + s.Substring(k + 1);
            }
            _content[parent.Line] = updated;
            _changeCount++;
            Reparse();
        }

        private void InsertAtRoot(string rel, string literal)
        {
            string line = rel + " = " + literal;
            if (_rootLastContentLine >= 0)
            {
                InsertLine(_rootLastContentLine + 1, line);
            }
            else if (_firstHeaderLine >= 0)
            {
                int idx = _firstHeaderLine;
                while (idx > 0 && IsCommentLine(_content[idx - 1])) idx--;
                InsertLine(idx, line);
                InsertLine(idx + 1, string.Empty);
            }
            else
            {
                InsertLine(_content.Count, line);
            }
            Reparse();
        }

        private void AppendTable(string table, string rel, string literal)
        {
            if (_content.Count > 0 && _content[_content.Count - 1].Trim().Length > 0)
            {
                InsertLine(_content.Count, string.Empty);
            }
            InsertLine(_content.Count, "[" + table + "]");
            InsertLine(_content.Count, rel + " = " + literal);
            if (_term.Count > 0 && _term[_term.Count - 1].Length == 0) _term[_term.Count - 1] = _newline;
            Reparse();
        }

        private TomlTable FindTable(string path)
        {
            foreach (TomlTable t in _tables)
            {
                if (!t.IsArray && string.Equals(t.Path, path, StringComparison.Ordinal)) return t;
            }
            return null;
        }

        private bool HasArrayTable(string path)
        {
            foreach (TomlTable t in _tables)
            {
                if (t.IsArray && string.Equals(t.Path, path, StringComparison.Ordinal)) return true;
            }
            return false;
        }

        // Last dotted key (outside inline tables) that already defines keys under prefix,
        // written in a table at or above prefix, e.g. "brain.provider = .." inside [routing].
        private TomlEntry FindLastDottedSibling(string prefix)
        {
            string dotted = prefix + ".";
            TomlEntry best = null;
            foreach (TomlEntry e in _entries)
            {
                if (e.InsideInline || e.InArrayTable) continue;
                if (!e.FullPath.StartsWith(dotted, StringComparison.Ordinal)) continue;
                bool tableAbove = e.TablePath.Length == 0
                    || string.Equals(prefix, e.TablePath, StringComparison.Ordinal)
                    || prefix.StartsWith(e.TablePath + ".", StringComparison.Ordinal);
                if (!tableAbove) continue;
                if (best == null || e.EndLine > best.EndLine) best = e;
            }
            return best;
        }

        // ------------------------------------------------------------------ parsing

        private void Load(string text)
        {
            _content.Clear();
            _term.Clear();
            int crlf = 0;
            int lf = 0;
            int start = 0;
            for (int i = 0; i < text.Length; i++)
            {
                if (text[i] != '\n') continue;
                if (i > start && text[i - 1] == '\r')
                {
                    _content.Add(text.Substring(start, i - 1 - start));
                    _term.Add("\r\n");
                    crlf++;
                }
                else
                {
                    _content.Add(text.Substring(start, i - start));
                    _term.Add("\n");
                    lf++;
                }
                start = i + 1;
            }
            if (start < text.Length)
            {
                _content.Add(text.Substring(start));
                _term.Add(string.Empty);
            }
            _newline = (lf > crlf) ? "\n" : "\r\n";
            Reparse();
        }

        private void MarkContent(TomlTable t, int line)
        {
            if (t != null) t.LastContentLine = line;
            else _rootLastContentLine = line;
        }

        private void Reparse()
        {
            _entries.Clear();
            _tables.Clear();
            _warnings.Clear();
            _rootLastContentLine = -1;
            _firstHeaderLine = -1;

            string table = string.Empty;
            bool tableIsArray = false;
            TomlTable current = null;
            bool inMulti = false;
            StrState mstate = StrState.None;
            int mdepth = 0;
            TomlEntry pending = null;

            for (int li = 0; li < _content.Count; li++)
            {
                string s = _content[li];

                if (inMulti)
                {
                    int pos = 0;
                    int ignoredEnd;
                    bool done = ScanValue(s, ref pos, ref mstate, ref mdepth, out ignoredEnd);
                    MarkContent(current, li);
                    if (pending != null)
                    {
                        pending.EndLine = li;
                        string mlTerm = (li > 0) ? _term[li - 1] : "\n";
                        if (done)
                        {
                            int mlEnd = ignoredEnd;
                            if (mlEnd < 0) mlEnd = 0;
                            if (mlEnd > s.Length) mlEnd = s.Length;
                            pending.Raw = pending.Raw + mlTerm + s.Substring(0, mlEnd);
                        }
                        else
                        {
                            pending.Raw = pending.Raw + mlTerm + s;
                        }
                    }
                    if (done)
                    {
                        inMulti = false;
                        pending = null;
                    }
                    continue;
                }

                int p = SkipWs(s, 0, s.Length);
                if (p >= s.Length || s[p] == '#') continue;

                if (s[p] == '[')
                {
                    bool isArray = (p + 1 < s.Length && s[p + 1] == '[');
                    List<string> hsegs;
                    int hafter;
                    TomlTable t = new TomlTable();
                    t.HeaderLine = li;
                    t.LastContentLine = li;
                    if (!TryParseKey(s, p + (isArray ? 2 : 1), s.Length, out hsegs, out hafter))
                    {
                        // Unknown header: fence off its keys so they are never edited.
                        _warnings.Add("Line " + (li + 1) + ": unrecognised table header.");
                        t.Path = "?line" + (li + 1);
                        t.IsArray = true;
                    }
                    else
                    {
                        int q = SkipWs(s, hafter, s.Length);
                        bool closedOk = isArray
                            ? (q + 1 < s.Length && s[q] == ']' && s[q + 1] == ']')
                            : (q < s.Length && s[q] == ']');
                        if (!closedOk) _warnings.Add("Line " + (li + 1) + ": table header is not closed.");
                        t.Path = JoinSegs(hsegs);
                        t.IsArray = isArray;
                    }
                    _tables.Add(t);
                    current = t;
                    table = t.Path;
                    tableIsArray = t.IsArray;
                    if (_firstHeaderLine < 0) _firstHeaderLine = li;
                    continue;
                }

                List<string> ksegs;
                int kafter;
                if (!TryParseKey(s, p, s.Length, out ksegs, out kafter))
                {
                    _warnings.Add("Line " + (li + 1) + ": unrecognised line.");
                    MarkContent(current, li);
                    continue;
                }
                int eq = SkipWs(s, kafter, s.Length);
                if (eq >= s.Length || s[eq] != '=')
                {
                    _warnings.Add("Line " + (li + 1) + ": expected '=' after key.");
                    MarkContent(current, li);
                    continue;
                }

                int vs = SkipWs(s, eq + 1, s.Length);
                int scanPos = vs;
                StrState st = StrState.None;
                int depth = 0;
                int valueEnd;
                bool complete = ScanValue(s, ref scanPos, ref st, ref depth, out valueEnd);
                if (valueEnd < vs) valueEnd = vs;

                TomlEntry entry = new TomlEntry();
                entry.RelKey = JoinSegs(ksegs);
                entry.TablePath = table;
                entry.FullPath = CombinePath(table, entry.RelKey);
                entry.Line = li;
                entry.EndLine = li;
                entry.ValueStart = vs;
                entry.ValueEnd = valueEnd;
                entry.MultiLine = !complete;
                entry.InArrayTable = tableIsArray;
                entry.Raw = s.Substring(vs, valueEnd - vs);
                _entries.Add(entry);
                MarkContent(current, li);

                if (!complete)
                {
                    inMulti = true;
                    mstate = st;
                    mdepth = depth;
                    pending = entry;
                }
                else if (entry.Raw.Length >= 2 && entry.Raw[0] == '{' && entry.Raw[entry.Raw.Length - 1] == '}')
                {
                    entry.IsInlineTable = true;
                    entry.InlineOpen = vs;
                    entry.InlineClose = valueEnd - 1;
                    ParseInline(li, s, entry.InlineOpen, entry.InlineClose, entry.FullPath, table, tableIsArray, 0);
                }
            }
        }

        private void ParseInline(int li, string s, int open, int close, string basePath, string tablePath, bool inArray, int level)
        {
            if (level > 8) return;
            int p = open + 1;
            while (p < close)
            {
                p = SkipWs(s, p, close);
                if (p >= close) break;
                if (s[p] == ',')
                {
                    p++;
                    continue;
                }
                List<string> segs;
                int after;
                if (!TryParseKey(s, p, close, out segs, out after)) return;
                int eq = SkipWs(s, after, close);
                if (eq >= close || s[eq] != '=') return;
                int vs = SkipWs(s, eq + 1, close);
                int ve = FindInlineValueEnd(s, vs, close);
                int te = ve;
                while (te > vs && (s[te - 1] == ' ' || s[te - 1] == '\t')) te--;

                TomlEntry e = new TomlEntry();
                e.RelKey = JoinSegs(segs);
                e.FullPath = CombinePath(basePath, e.RelKey);
                e.TablePath = tablePath;
                e.Line = li;
                e.EndLine = li;
                e.ValueStart = vs;
                e.ValueEnd = te;
                e.InsideInline = true;
                e.InArrayTable = inArray;
                e.Raw = s.Substring(vs, te - vs);
                _entries.Add(e);

                if (te - vs >= 2 && s[vs] == '{' && s[te - 1] == '}')
                {
                    e.IsInlineTable = true;
                    e.InlineOpen = vs;
                    e.InlineClose = te - 1;
                    ParseInline(li, s, vs, te - 1, e.FullPath, tablePath, inArray, level + 1);
                }
                p = (ve > p) ? ve : p + 1;
            }
        }

        private static int FindInlineValueEnd(string s, int start, int limit)
        {
            int depth = 0;
            StrState st = StrState.None;
            int i = start;
            while (i < limit)
            {
                char c = s[i];
                if (st == StrState.Basic)
                {
                    if (c == '\\') { i += 2; continue; }
                    if (c == '"') st = StrState.None;
                    i++;
                    continue;
                }
                if (st == StrState.Literal)
                {
                    if (c == '\'') st = StrState.None;
                    i++;
                    continue;
                }
                if (st == StrState.MultiBasic)
                {
                    if (c == '\\') { i += 2; continue; }
                    if (c == '"' && At(s, i, "\"\"\""))
                    {
                        int j = i + 3;
                        while (j < limit && s[j] == '"' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        continue;
                    }
                    i++;
                    continue;
                }
                if (st == StrState.MultiLiteral)
                {
                    if (c == '\'' && At(s, i, "'''"))
                    {
                        int j = i + 3;
                        while (j < limit && s[j] == '\'' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        continue;
                    }
                    i++;
                    continue;
                }
                if (c == '"')
                {
                    if (At(s, i, "\"\"\"")) { st = StrState.MultiBasic; i += 3; }
                    else { st = StrState.Basic; i++; }
                    continue;
                }
                if (c == '\'')
                {
                    if (At(s, i, "'''")) { st = StrState.MultiLiteral; i += 3; }
                    else { st = StrState.Literal; i++; }
                    continue;
                }
                if (c == '[' || c == '{') { depth++; i++; continue; }
                if (c == ']' || c == '}') { if (depth > 0) depth--; i++; continue; }
                if (c == ',' && depth == 0) return i;
                i++;
            }
            return limit;
        }

        // Scans a value (or the continuation of a multi-line value). Returns true when the
        // value is complete on this line; valueEnd is the end of the value before any
        // trailing whitespace or comment.
        private static bool ScanValue(string s, ref int pos, ref StrState st, ref int depth, out int valueEnd)
        {
            int n = s.Length;
            int i = pos;
            int lastSig = pos;
            while (i < n)
            {
                char c = s[i];
                if (st == StrState.Basic)
                {
                    if (c == '\\') { i += 2; lastSig = Math.Min(i, n); continue; }
                    if (c == '"') st = StrState.None;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (st == StrState.Literal)
                {
                    if (c == '\'') st = StrState.None;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (st == StrState.MultiBasic)
                {
                    if (c == '\\') { i += 2; lastSig = Math.Min(i, n); continue; }
                    if (c == '"' && At(s, i, "\"\"\""))
                    {
                        int j = i + 3;
                        while (j < n && s[j] == '"' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        lastSig = i;
                        continue;
                    }
                    i++;
                    lastSig = i;
                    continue;
                }
                if (st == StrState.MultiLiteral)
                {
                    if (c == '\'' && At(s, i, "'''"))
                    {
                        int j = i + 3;
                        while (j < n && s[j] == '\'' && j - i < 5) j++;
                        st = StrState.None;
                        i = j;
                        lastSig = i;
                        continue;
                    }
                    i++;
                    lastSig = i;
                    continue;
                }

                if (c == '#')
                {
                    valueEnd = lastSig;
                    pos = n;
                    return depth == 0;
                }
                if (c == '"')
                {
                    if (At(s, i, "\"\"\"")) { st = StrState.MultiBasic; i += 3; }
                    else { st = StrState.Basic; i++; }
                    lastSig = i;
                    continue;
                }
                if (c == '\'')
                {
                    if (At(s, i, "'''")) { st = StrState.MultiLiteral; i += 3; }
                    else { st = StrState.Literal; i++; }
                    lastSig = i;
                    continue;
                }
                if (c == '[' || c == '{')
                {
                    depth++;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (c == ']' || c == '}')
                {
                    if (depth > 0) depth--;
                    i++;
                    lastSig = i;
                    continue;
                }
                if (c == ' ' || c == '\t')
                {
                    i++;
                    continue;
                }
                i++;
                lastSig = i;
            }

            if (lastSig > n) lastSig = n;
            valueEnd = lastSig;
            pos = n;
            // Single-line strings cannot continue on the next line; do not swallow following lines.
            if (st == StrState.Basic || st == StrState.Literal) st = StrState.None;
            return st == StrState.None && depth == 0;
        }

        private static bool TryParseKey(string s, int p, int limit, out List<string> segs, out int after)
        {
            segs = new List<string>();
            after = p;
            int i = SkipWs(s, p, limit);
            while (true)
            {
                if (i >= limit) return false;
                char c = s[i];
                string seg;
                if (c == '"')
                {
                    int j = i + 1;
                    bool closed = false;
                    while (j < limit)
                    {
                        if (s[j] == '\\') { j += 2; continue; }
                        if (s[j] == '"') { closed = true; break; }
                        j++;
                    }
                    if (!closed) return false;
                    seg = UnescapeBasic(s.Substring(i + 1, j - i - 1));
                    i = j + 1;
                }
                else if (c == '\'')
                {
                    int j = s.IndexOf('\'', i + 1);
                    if (j < 0 || j >= limit) return false;
                    seg = s.Substring(i + 1, j - i - 1);
                    i = j + 1;
                }
                else
                {
                    int j = i;
                    while (j < limit && IsBareKeyChar(s[j])) j++;
                    if (j == i) return false;
                    seg = s.Substring(i, j - i);
                    i = j;
                }
                segs.Add(NormalizeSegment(seg));
                int k = SkipWs(s, i, limit);
                if (k < limit && s[k] == '.')
                {
                    i = SkipWs(s, k + 1, limit);
                    continue;
                }
                after = i;
                return true;
            }
        }

        // ------------------------------------------------------------------ helpers

        private static string NormalizePathText(string path)
        {
            if (path == null) return null;
            string p = path.Trim();
            if (p.Length == 0) return string.Empty;
            List<string> segs;
            int after;
            if (!TryParseKey(p, 0, p.Length, out segs, out after)) return null;
            if (SkipWs(p, after, p.Length) != p.Length) return null;
            return JoinSegs(segs);
        }

        private static string NormalizeSegment(string seg)
        {
            if (seg.Length > 0)
            {
                bool bare = true;
                foreach (char c in seg)
                {
                    if (!IsBareKeyChar(c)) { bare = false; break; }
                }
                if (bare) return seg;
            }
            return FormatBasicString(seg);
        }

        private static string Unquote(string seg)
        {
            if (seg.Length >= 2 && seg[0] == '"' && seg[seg.Length - 1] == '"') return UnescapeBasic(seg.Substring(1, seg.Length - 2));
            return seg;
        }

        private static string JoinSegs(List<string> segs)
        {
            return string.Join(".", segs.ToArray());
        }

        public static string CombinePath(string table, string rel)
        {
            if (string.IsNullOrEmpty(table)) return rel ?? string.Empty;
            if (string.IsNullOrEmpty(rel)) return table;
            return table + "." + rel;
        }

        public static string[] SplitPath(string path)
        {
            List<string> parts = new List<string>();
            if (string.IsNullOrEmpty(path)) return parts.ToArray();
            StringBuilder sb = new StringBuilder();
            bool inQuote = false;
            for (int i = 0; i < path.Length; i++)
            {
                char c = path[i];
                if (inQuote)
                {
                    sb.Append(c);
                    if (c == '\\' && i + 1 < path.Length)
                    {
                        sb.Append(path[i + 1]);
                        i++;
                        continue;
                    }
                    if (c == '"') inQuote = false;
                    continue;
                }
                if (c == '"') { inQuote = true; sb.Append(c); continue; }
                if (c == '.') { parts.Add(sb.ToString()); sb.Length = 0; continue; }
                sb.Append(c);
            }
            parts.Add(sb.ToString());
            return parts.ToArray();
        }

        private static void AddUnique(List<string> list, string value)
        {
            if (!string.IsNullOrEmpty(value) && !list.Contains(value)) list.Add(value);
        }

        private static bool IsBareKeyChar(char c)
        {
            return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
        }

        private static int SkipWs(string s, int p, int limit)
        {
            while (p < limit && (s[p] == ' ' || s[p] == '\t')) p++;
            return p;
        }

        private static bool At(string s, int i, string token)
        {
            return i + token.Length <= s.Length && string.CompareOrdinal(s, i, token, 0, token.Length) == 0;
        }

        private static bool IsCommentLine(string s)
        {
            string t = s.TrimStart(' ', '\t');
            return t.Length > 0 && t[0] == '#';
        }

        private static string LeadingWhitespace(string s)
        {
            int i = 0;
            while (i < s.Length && (s[i] == ' ' || s[i] == '\t')) i++;
            return s.Substring(0, i);
        }

        private static string Shorten(string s)
        {
            if (s == null) return string.Empty;
            return (s.Length > 60) ? s.Substring(0, 57) + "..." : s;
        }

        private static string FormatStringLike(string oldRaw, string value)
        {
            // Keep a literal ('...') string literal when the new value can be written that way.
            if (oldRaw != null && oldRaw.Length >= 2 && oldRaw[0] == '\'' && !oldRaw.StartsWith("'''"))
            {
                bool ok = value.IndexOf('\'') < 0;
                foreach (char c in value)
                {
                    if ((c < 0x20 && c != '\t') || c == 0x7F) { ok = false; break; }
                }
                if (ok) return "'" + value + "'";
            }
            return FormatBasicString(value);
        }

        public static string FormatBasicString(string value)
        {
            StringBuilder sb = new StringBuilder("\"");
            foreach (char c in value ?? string.Empty)
            {
                switch (c)
                {
                    case '"': sb.Append("\\\""); break;
                    case '\\': sb.Append("\\\\"); break;
                    case '\b': sb.Append("\\b"); break;
                    case '\t': sb.Append("\\t"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\f': sb.Append("\\f"); break;
                    case '\r': sb.Append("\\r"); break;
                    default:
                        if (c < 0x20 || c == 0x7F) sb.Append("\\u").Append(((int)c).ToString("X4"));
                        else sb.Append(c);
                        break;
                }
            }
            sb.Append('"');
            return sb.ToString();
        }

        public static string DecodeScalar(string raw)
        {
            if (raw == null) return null;
            string t = raw.Trim();
            if (t.Length >= 6 && t.StartsWith("\"\"\"") && t.EndsWith("\"\"\""))
            {
                string inner = t.Substring(3, t.Length - 6);
                if (inner.StartsWith("\r\n")) inner = inner.Substring(2);
                else if (inner.StartsWith("\n")) inner = inner.Substring(1);
                return UnescapeBasic(inner);
            }
            if (t.Length >= 6 && t.StartsWith("'''") && t.EndsWith("'''"))
            {
                string litInner = t.Substring(3, t.Length - 6);
                if (litInner.StartsWith("\r\n")) litInner = litInner.Substring(2);
                else if (litInner.StartsWith("\n")) litInner = litInner.Substring(1);
                return litInner;
            }
            if (t.Length >= 2 && t[0] == '"' && t[t.Length - 1] == '"') return UnescapeBasic(t.Substring(1, t.Length - 2));
            if (t.Length >= 2 && t[0] == '\'' && t[t.Length - 1] == '\'') return t.Substring(1, t.Length - 2);
            return t;
        }

        public static string UnescapeBasic(string s)
        {
            if (string.IsNullOrEmpty(s) || s.IndexOf('\\') < 0) return s ?? string.Empty;
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (c != '\\' || i + 1 >= s.Length)
                {
                    sb.Append(c);
                    continue;
                }
                i++;
                char n = s[i];
                switch (n)
                {
                    case 'b': sb.Append('\b'); break;
                    case 't': sb.Append('\t'); break;
                    case 'n': sb.Append('\n'); break;
                    case 'f': sb.Append('\f'); break;
                    case 'r': sb.Append('\r'); break;
                    case 'e': sb.Append('\u001B'); break;
                    case '"': sb.Append('"'); break;
                    case '\\': sb.Append('\\'); break;
                    case 'u':
                    case 'U':
                        {
                            int len = (n == 'u') ? 4 : 8;
                            int cp;
                            if (i + len < s.Length
                                && int.TryParse(s.Substring(i + 1, len), System.Globalization.NumberStyles.HexNumber,
                                    System.Globalization.CultureInfo.InvariantCulture, out cp))
                            {
                                try { sb.Append(char.ConvertFromUtf32(cp)); }
                                catch { sb.Append('\uFFFD'); }
                                i += len;
                            }
                            else
                            {
                                sb.Append('\\').Append(n);
                            }
                            break;
                        }
                    default:
                        sb.Append('\\').Append(n);
                        break;
                }
            }
            return sb.ToString();
        }
    }

    public static class WindowAlert
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct FLASHWINFO
        {
            public uint cbSize;
            public IntPtr hwnd;
            public uint dwFlags;
            public uint uCount;
            public uint dwTimeout;
        }

        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool FlashWindowEx(ref FLASHWINFO pwfi);

        public static void FlashTaskbar(IntPtr hwnd, uint count)
        {
            if (hwnd == IntPtr.Zero) return;
            FLASHWINFO fi = new FLASHWINFO();
            fi.cbSize = (uint)Marshal.SizeOf(typeof(FLASHWINFO));
            fi.hwnd = hwnd;
            fi.dwFlags = 0x00000002u | 0x0000000Cu; // FLASHW_TRAY | FLASHW_TIMERNOFG
            fi.uCount = count;
            fi.dwTimeout = 0;
            try { FlashWindowEx(ref fi); } catch { }
        }
    }
}

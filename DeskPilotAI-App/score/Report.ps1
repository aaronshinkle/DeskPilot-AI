# The results of Score.ps1 as two tables: one line per version, one line per task. Usage: Report.ps1 -Out <folder with results.csv>
param([Parameter(Mandatory)][string]$Out)
function Mid($v){$s=@($v|%{[double]$_}|sort);if($s.Count%2){$s[($s.Count-1)/2]}else{($s[$s.Count/2-1]+$s[$s.Count/2])/2}}
$r=Import-Csv "$Out\results.csv";$key={"$($_.version) $($_.model) $($_.extra)".Trim()}
$r|group $key|%{$g=$_.Group;[pscustomobject]@{Version=$_.Name;Runs=$g.Count;Done="$(@($g|?{$_.done -eq 1}).Count) of $($g.Count)";Points="{0:p0}" -f (($g|%{[double]$_.points/[double]$_.of}|measure -Average).Average);'Middle time'="$(Mid $g.seconds) s";'All time'="$([int]($g|measure seconds -Sum).Sum) s";Answers=($g|measure answers -Sum).Sum;'Clicks on nothing'="$(($g|measure nothing -Sum).Sum) of $(($g|measure clicks -Sum).Sum)";'Input tokens'=($g|measure input -Sum).Sum;Output=($g|measure output -Sum).Sum}}|ft -AutoSize|Out-String -Width 260
$r|group task|%{$o=[ordered]@{Task=$_.Name};$_.Group|group $key|%{$o[$_.Name]=($_.Group|%{"$($_.points)/$($_.of) $([int]$_.seconds)s$(if($_.end -ne 'completed'){' '+$_.end})"}) -join ', '};[pscustomobject]$o}|fl|Out-String -Width 260

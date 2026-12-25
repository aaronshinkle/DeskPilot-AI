# Makes index.html from questions.txt. The page holds only hashes of the right answers.
use strict; use JSON::PP; my @q; open my $f,'<',"questions.txt" or die; my $n=0;
sub h{my $x=2166136261; for(unpack 'C*',"dp-bio|$_[0]"){$x^=$_; $x=($x*16777619)%4294967296} sprintf '%08x',$x}
srand(20261225);
while(<$f>){ s/\r?\n$//; next if /^#/||!/\S/; my($k,$t,@o)=split /\|/; my @right;
 if($k eq 'N'){push @q,{k=>$k,t=>$t,o=>[],a=>h("$n|$o[0]")}}
 else{ if($k eq 'C'){@right=($o[0])}else{@right=map{substr $_,1}grep{/^\+/}@o; s/^\+// for @o}
  my @s=@o; for my $i(reverse 1..$#s){my $j=int rand($i+1);@s[$i,$j]=@s[$j,$i]} 
  push @q,{k=>$k,t=>$t,o=>\@s,a=>h("$n|".join('|',sort @right))} }
 $n++ }
my $d=JSON::PP->new->canonical->encode(\@q); open my $t,'<',"template.html" or die; local $/; my $p=<$t>; $p=~s/__DATA__/$d/; open my $o,'>:raw',"index.html"; print $o $p; print scalar(@q)," questions\n";

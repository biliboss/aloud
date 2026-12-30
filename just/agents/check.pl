# check.pl [LEVELS]: from AGENTS.md, every file of the project is at most LEVELS links away (2), and no link is broken.
# A link to a folder gives the files in it, not those of its subfolders: each folder has to be named.
use strict; use warnings; use File::Basename;
my $levels = shift // 2;
my %file = map { chomp; -e $_ ? ($_ => 1) : () } `git ls-files --cached --others --exclude-standard`;
$file{'AGENTS.md'} or die "no AGENTS.md here\n";
my (%level, @bad); $level{'AGENTS.md'} = 0;
my @next = ('AGENTS.md');
while (defined(my $from = shift @next)) {
    next unless $from =~ /\.md$/;
    open my $in, '<', $from or die "$from: $!\n";
    my $code = 0;
    while (<$in>) {
        $code = !$code if /^\s*```/;
        next if $code;
        s/`[^`]*`//g;
        while (/\]\(([^)\s]+)\)/g) {
            my $link = $1 =~ s/#.*//r;
            next if $link eq '' or $link =~ /^[a-z]+:/;
            my @path;
            my $dir = dirname($from);
            for (split m{/}, ($dir eq '.' ? '' : "$dir/") . $link) {
                next if $_ eq '' or $_ eq '.';
                if ($_ ne '..') { push @path, $_ } elsif (@path) { pop @path } else { @path = ('..'); last }
            }
            my $to = join '/', @path;
            my @found = $file{$to} ? $to : grep { dirname($_) eq $to } keys %file;
            push @bad, "$from:$.: the link to $link leads to no file of the project" unless @found;
            for (sort @found) { next if exists $level{$_}; $level{$_} = $level{$from} + 1; push @next, $_ }
        }
    }
}
# just/mirror is not in the public repository, so AGENTS.md cannot name it
for (sort grep { !m{^just/mirror/} } keys %file) {
    if (!exists $level{$_}) { push @bad, "$_: no link leads to it from AGENTS.md" }
    elsif ($level{$_} > $levels) { push @bad, "$_: $level{$_} links from AGENTS.md, and the limit is $levels" }
}
if (@bad) { print STDERR "$_\n" for @bad; exit 1 }
my @count; $count[$_]++ for values %level;
print "AGENTS.md leads to all: " . join(', ', map { ($count[$_] // 0) . " files at $_ link" . ($_ == 1 ? '' : 's') } 1 .. $#count) . "\n";

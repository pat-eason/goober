#!/usr/bin/perl
# A stand-in for Codex. Written by hand from what docs/CODEX.md says about its
# arguments, its `-c` and its hooks, and from nothing else. It never looks into
# Codex's own folder, and talks to nobody but the engine's hook socket.
#
# Its hooks run only once the user has trusted them: here, when the file
# "trusted" is in its home folder. Like Codex it runs each hook's command as
# shell text, with `/bin/sh -c`, in a session of its own, with its environment.
#
# It takes orders from the test through a pipe in a folder of its own, and says
# in the file "done" what came of each, as the stand-in for Claude Code does.

use strict;
use warnings;
use Cwd qw(getcwd);
use JSON::PP;
use POSIX qw(WNOHANG);
use Time::HiRes qw(time);
use Socket qw(AF_UNIX SOCK_STREAM sockaddr_un);

$| = 1;
my $home = $ENV{HOME};
my $json = JSON::PP->new->utf8->canonical;

sub read_all {
    my ($path) = @_;
    open(my $file, '<', $path) or return undef;
    local $/;
    my $text = <$file>;
    return defined $text ? $text : '';
}

sub append {
    my ($path, $text) = @_;
    open(my $file, '>>', $path) or die;
    syswrite($file, $text);
}

my $help = <<'HELP';
Codex CLI

Usage: codex [OPTIONS] [PROMPT]
       codex [OPTIONS] <COMMAND> [ARGS]

Options:
      --no-daemon
          Run without the shared background server, even if it is already running
HELP

if (@ARGV == 1 && $ARGV[0] eq '--version') {
    append("$home/asked-version", "$0\n");
    print read_all("$home/version") // "codex-cli 0.179.0\n";
    exit 0;
}
if (@ARGV == 1 && $ARGV[0] eq '--help') {
    append("$home/asked-help", "$0\n");
    print read_all("$home/help") // $help;
    exit 0;
}

# As Codex's parser would take them, and only what Goober may pass: anything
# else ends it, as an unknown option would.
sub refuse { print "error: unexpected argument\n"; exit 2 }
my @arguments = @ARGV;
my $resumes = @arguments && $arguments[0] eq 'resume';
shift @arguments if $resumes;
my ($hooks_value, $session, @prompt);
while (@arguments) {
    my $it = shift @arguments;
    if ($it eq '--no-daemon') { }
    elsif ($it eq '-c') { refuse() if defined $hooks_value; $hooks_value = shift @arguments }
    elsif ($it eq '--') {
        if (-e "$home/refuses-dashes") { refuse() }
        $session = shift @arguments if $resumes;
        @prompt = @arguments;
        @arguments = ();
    }
    else { refuse() }
}
refuse() if @prompt > 1 || !defined $hooks_value || ($resumes && !defined $session);

# The hooks of `-c`: one command for each event, in a TOML basic string.
my %hooks;
my $value = $hooks_value;
$value =~ s/^hooks=//;
while ($value =~ /(\w+)=\[\{hooks=\[\{type="command",command="((?:[^"\\]|\\.)*)"/g) {
    my ($event, $command) = ($1, $2);
    $command =~ s/\\u([0-9A-F]{4})/chr(hex($1))/ge;
    $command =~ s/\\(["\\])/$1/g;
    $hooks{$event} = $command;
}

$session //= join('-', map { join('', map { sprintf('%x', int(rand(16))) } 1 .. $_) } (8, 4, 4, 4, 12));

mkdir "$home/tools";
my $dir = "$home/tools/$ENV{GOOBER_TERMINAL_ID}";
mkdir $dir or die;

my $fired = 0;

sub fire {
    my ($event, $order) = @_;
    my $input = $order->{raw} // $json->encode({
        session_id => $session,
        turn_id => 'u1',
        transcript_path => undef,
        cwd => getcwd(),
        hook_event_name => $event,
        model => 'm',
        permission_mode => 'default',
        %{ $order->{input} // {} },
    });
    my @results;
    return \@results unless -e "$home/trusted";
    my $command = $hooks{$event} // return \@results;
    my $name = "$dir/" . ++$fired;
    append("$name.in", $input);
    my $child = fork // die;
    if (!$child) {
        POSIX::setsid();
        if ($order->{from_a_child}) {
            my $other = fork // die;
            if ($other) { waitpid($other, 0); POSIX::_exit($? >> 8) }
        }
        open(STDIN, '<', "$name.in") or POSIX::_exit(90);
        open(STDOUT, '>', "$name.out") or POSIX::_exit(90);
        open(STDERR, '>', "$name.err") or POSIX::_exit(90);
        exec '/bin/sh', '-c', $command;
        POSIX::_exit(91);
    }
    waitpid($child, 0);
    push @results, {
        status => $?,
        printed => read_all("$name.out") . read_all("$name.err"),
    };
    return \@results;
}

# Report something itself, as a program in its terminal could.
sub report {
    my ($event, $input) = @_;
    while (1) {
        socket(my $socket, AF_UNIX, SOCK_STREAM, 0) or die;
        connect($socket, sockaddr_un($ENV{GOOBER_HOOK_SOCKET})) or next;
        syswrite($socket, $json->encode({
            token => $ENV{GOOBER_HOOK_TOKEN},
            at => 0 + sprintf('%.0f', time * 1_000_000),
            event => $event,
            %$input,
        }));
        shutdown($socket, 1);
        sysread($socket, my $nothing, 1);
        return;
    }
}

POSIX::mkfifo("$dir/orders", 0600) or die;
open(my $orders, '+<', "$dir/orders") or die;

# A session starts with its first turn, and with a prompt that is the first.
if (@prompt) {
    fire('SessionStart', { input => { source => $resumes ? 'resume' : 'startup' } });
    fire('UserPromptSubmit', { input => { prompt => $prompt[0] } });
}

append("$dir/token", $ENV{GOOBER_HOOK_TOKEN} // '');
append("$dir/call.new", $json->encode({
    argv => \@ARGV,
    cwd => getcwd(),
    session => $session,
    hooks => \%hooks,
    # Every variable of Codex's own that it was given. There must be none.
    codex_vars => [sort grep { /^CODEX_/ } keys %ENV],
    mentions_off => $ENV{CLAUDE_CODE_DISABLE_FILE_MENTIONS},
    pid => $$ + 0,
}));
rename "$dir/call.new", "$dir/call" or die;
print "ready\n";

while (defined(my $line = <$orders>)) {
    my $order = $json->decode($line);
    my $result = [];
    # The user sends the first prompt: the session starts now.
    if ($order->{turn}) {
        fire('SessionStart', { input => { source => $resumes ? 'resume' : 'startup' } });
        $result = fire('UserPromptSubmit', { input => { prompt => $order->{turn} } });
    }
    if (defined $order->{fire}) { $result = fire($order->{fire}, $order) }
    report($order->{report}, $order->{input} // {}) if defined $order->{report};
    if (defined $order->{session}) { $session = $order->{session} }
    append("$dir/done", $json->encode({ result => $result }) . "\n");
    exit $order->{exit} if defined $order->{exit};
    1 while waitpid(-1, WNOHANG) > 0;
}

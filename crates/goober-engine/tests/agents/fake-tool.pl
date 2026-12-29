#!/usr/bin/perl
# A stand-in for a coding tool. Written by hand from what the documentation says
# about arguments, settings and hooks, and from nothing else.
#
# It takes orders from the test through a pipe in a folder of its own, and says
# in the file "done" what came of each. It talks to nobody else.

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

if (@ARGV && $ARGV[0] eq '--version') {
    append("$home/asked-version", "$0\n");
    print read_all("$home/version") // "2.1.348 (Claude Code)\n";
    exit 0;
}

my ($settings, $session, $source, @prompt);
my @arguments = @ARGV;
while (@arguments) {
    my $it = shift @arguments;
    if ($it eq '--settings') { $settings = shift @arguments }
    elsif ($it eq '--session-id') { ($session, $source) = (shift @arguments, 'startup') }
    elsif ($it eq '--resume') { ($session, $source) = (shift @arguments, 'resume') }
    elsif ($it =~ /^-/ || @prompt) { print "error: unknown option\n"; exit 1 }
    else { push @prompt, $it }
}

# As documented: it keeps a session once that has a message, and finds no other.
sub keep { mkdir "$home/kept"; append("$home/kept/$_[0]", '') }

if (($source // '') eq 'resume' && !-e "$home/kept/$session") {
    print "No conversation found with session ID: $session\n";
    exit 1;
}

mkdir "$home/tools";
my $dir = "$home/tools/$ENV{GOOBER_TERMINAL_ID}";
mkdir $dir or die;
my $hooks = $json->decode(read_all($settings))->{hooks};

# The input goes through a file, so that a large one does not need a second
# process to write it.
my $fired = 0;

sub fire {
    my ($event, $order) = @_;
    # Its user can go back only to one that it has kept.
    my $has_words = $event eq 'UserPromptSubmit' || ($order->{input}{source} // '') eq 'resume';
    keep($order->{input}{session_id} // $session) if $has_words;
    my $input = $order->{raw} // $json->encode({
        session_id => $session,
        transcript_path => "/nowhere/$session.jsonl",
        cwd => getcwd(),
        hook_event_name => $event,
        permission_mode => 'default',
        %{ $order->{input} // {} },
    });
    my @results;
    for my $group (@{ $hooks->{$event} // [] }) {
        for my $hook (@{ $group->{hooks} }) {
            die unless $hook->{type} eq 'command' && ref $hook->{args};
            my $name = "$dir/" . ++$fired;
            append("$name.in", $input);
            my $child = fork // die;
            if (!$child) {
                # As documented: in a session of its own, without a terminal.
                POSIX::setsid();
                if ($order->{from_a_child}) {
                    my $other = fork // die;
                    if ($other) { waitpid($other, 0); POSIX::_exit($? >> 8) }
                }
                open(STDIN, '<', "$name.in") or POSIX::_exit(90);
                open(STDOUT, '>', "$name.out") or POSIX::_exit(90);
                open(STDERR, '>', "$name.err") or POSIX::_exit(90);
                exec { $hook->{command} } $hook->{command}, @{ $hook->{args} };
                POSIX::_exit(91);
            }
            next if $hook->{async} && !$order->{wait};
            waitpid($child, 0);
            push @results, {
                status => $?,
                printed => read_all("$name.out") . read_all("$name.err"),
            };
        }
    }
    return \@results;
}

# Report something itself, with more patience than a hook has. The engine closes
# the connection of a run it turns away, maybe before anything is written. That
# must not end this program.
sub report {
    my ($event, $input) = @_;
    keep($session) if $event eq 'UserPromptSubmit';
    local $SIG{PIPE} = 'IGNORE';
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

# Programs in this terminal that connect to the engine without end. "hold" sends
# one byte on each connection and keeps it, "storm" closes it at once.
my @flooders;

sub flood {
    my ($how) = @_;
    for my $number (1 .. 4) {
        my $child = fork // die;
        if ($child) { push @flooders, $child; next }
        my $made = 0;
        my @held;
        my $over = 0;
        $SIG{TERM} = sub { $over = 1 };
        $SIG{PIPE} = 'IGNORE';
        while (!$over) {
            socket(my $socket, AF_UNIX, SOCK_STREAM, 0) or next;
            connect($socket, sockaddr_un($ENV{GOOBER_HOOK_SOCKET})) or next;
            $made++;
            next if $how eq 'storm';
            syswrite($socket, '{');
            push @held, $socket;
            # Those that the engine has closed, so that there is always a try.
            shift @held if @held > 200;
        }
        append("$dir/flooded.$number", "$made");
        POSIX::_exit(0);
    }
}

# Ends them, and says how many connections there were.
sub calm {
    kill TERM => @flooders;
    waitpid($_, 0) for @flooders;
    my $made = 0;
    $made += read_all("$dir/flooded.$_") // 0 for 1 .. @flooders;
    unlink glob("$dir/flooded.*");
    @flooders = ();
    return $made;
}

# Moves these when its terminal is closed, and ends then.
sub move_at_end {
    my @moves = @_;
    $SIG{HUP} = sub { rename($_->[0], $_->[1]) or die for @moves; exit 0 };
}

POSIX::mkfifo("$dir/orders", 0600) or die;
open(my $orders, '+<', "$dir/orders") or die;

# The question whether the folder is trusted comes before any hook.
fire('SessionStart', { input => { source => $source } }) unless -e "$home/quiet";
fire('UserPromptSubmit', { input => { prompt => $prompt[0] } }) if @prompt && !-e "$home/quiet";

append("$dir/token", $ENV{GOOBER_HOOK_TOKEN} // '');
append("$dir/call.new", $json->encode({
    argv => \@ARGV,
    cwd => getcwd(),
    session => $session,
    settings_path => $settings,
    settings => read_all($settings),
    mentions_off => $ENV{CLAUDE_CODE_DISABLE_FILE_MENTIONS},
    pid => $$ + 0,
}));
rename "$dir/call.new", "$dir/call" or die;
print "ready\n";

while (defined(my $line = <$orders>)) {
    my $order = $json->decode($line);
    my $result = [];
    if (defined $order->{fire}) { $result = fire($order->{fire}, $order) }
    if (defined $order->{run_with_token}) {
        local $ENV{GOOBER_HOOK_TOKEN} = $order->{run_with_token};
        $result = fire($order->{event}, { wait => 1 });
    }
    report($order->{report}, $order->{input} // {}) if defined $order->{report};
    flood($order->{flood}) if defined $order->{flood};
    $result = [calm()] if $order->{calm};
    if (defined $order->{session}) { $session = $order->{session} }
    move_at_end(@{ $order->{moves_at_end} }) if defined $order->{moves_at_end};
    if (defined $order->{print}) { print $order->{print} }
    append("$dir/done", $json->encode({ result => $result }) . "\n");
    kill STOP => $$ if $order->{stop};
    exit $order->{exit} if defined $order->{exit};
    1 while waitpid(-1, WNOHANG) > 0;
}

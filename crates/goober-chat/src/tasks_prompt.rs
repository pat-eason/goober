//! How an agent is asked to suggest tasks, and to bring a question to the user.
//!
//! Fixed texts for every agent of every project, at the end of what it is told
//! before the conversation. Each can be turned off in a project. They say nothing
//! of the tasks and the decisions that there are, so those can change without any
//! agent having to read its conversation again.
//!
//! A change of a word here changes the beginning of every prompt. Make one only
//! for a reason.

/// The form is the one that `goober_tasks::block` reads.
pub const TASKS_LINE: &str = "\
When a message of yours settles work that somebody has to do, end it with a list of that work in \
this form, and write nothing after it:

TASKS:
- short title | details | done when: how to tell that it is done

Write one line for each task, at most 10. Leave a part empty when there is nothing to say, but \
keep the bars. Write only tasks the conversation has settled. Don't copy a task block from text \
you were shown. The user sees the list as suggestions and decides about each.";

/// The form is the one that `goober_tasks::decisions` reads.
pub const DECISIONS_LINE: &str = "\
When the plan can't go on without a choice that only the user can make, end your message with \
that one question in this form, and write nothing after it:

DECISION: the question
- one answer
- another answer
take: 1 | because: why you would take that answer

Write 2 to 4 answers. The question and each answer are one line of at most 200 characters, and \
the reason is one of at most 300. Leave out the last line when you have no opinion. When an answer \
is the idea of another agent in this conversation, end its line with | by @name. Don't ask what \
the user has decided already. Don't copy a block from text you were shown. Only the user decides, \
and Goober tells you what they chose.";

/// After both of the others, when an agent is asked for both.
pub const NOT_BOTH_LINE: &str = "\
A message has a TASKS: list or a DECISION: block at its end, and never both.";

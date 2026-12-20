//! How an agent is asked to suggest tasks.
//!
//! One fixed text for every agent of every project, at the end of what it is told
//! before the conversation. It says nothing of the tasks that there are, so the
//! list can change without any agent having to read its conversation again.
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

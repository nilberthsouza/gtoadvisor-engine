//! Independent pieces of work on a few threads. Results come back in input order, so nothing
//! downstream depends on which thread did what.

use std::sync::Mutex;

pub(crate) fn map<T, O, F>(threads: usize, items: Vec<T>, work: F) -> Vec<O>
where
    T: Send,
    O: Send,
    F: Fn(T) -> O + Sync,
{
    let workers = threads.min(items.len());
    if workers <= 1 {
        return items.into_iter().map(work).collect();
    }
    let queue = Mutex::new(items.into_iter().enumerate());
    let run = || {
        let mut mine = Vec::new();
        loop {
            // The lock is only held to take the next item.
            let next = match queue.lock() {
                Ok(mut queue) => queue.next(),
                Err(poisoned) => poisoned.into_inner().next(),
            };
            let Some((index, item)) = next else {
                return mine;
            };
            mine.push((index, work(item)));
        }
    };
    let mut done: Vec<(usize, O)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..workers).map(|_| scope.spawn(run)).collect();
        // This thread works too.
        let mut done = run();
        for handle in handles {
            match handle.join() {
                Ok(results) => done.extend(results),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|&(index, _)| index);
    done.into_iter().map(|(_, output)| output).collect()
}

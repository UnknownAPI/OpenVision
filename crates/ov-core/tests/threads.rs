//! The budget of threads belongs to the process, so its numbers are looked at
//! in a process of their own, one after the other.

use ov_core::threads::{lease, occupy, set_capacity, set_reserved, urgent, usage};

#[test]
fn a_lease_gives_what_is_free_and_gives_it_back() {
    set_capacity(4);
    let first = lease(2);
    assert_eq!((first.extra(), first.threads()), (2, 3));
    let second = lease(5);
    assert_eq!(second.extra(), 1);
    assert_eq!(lease(1).extra(), 0);
    drop(first);
    assert_eq!(lease(5).extra(), 2);
    drop(second);
    let library = occupy(7);
    assert_eq!(lease(1).extra(), 0);
    drop(library);
    assert_eq!(usage().leased, 0);

    // What somebody waits for finds the threads others leave.
    set_capacity(6);
    set_reserved(2);
    let background = lease(9);
    assert_eq!(background.extra(), 3);
    assert_eq!(lease(9).extra(), 0);
    assert_eq!(urgent(|| lease(9).extra()), 2);
    drop(background);
    assert_eq!(usage().leased, 0);
}

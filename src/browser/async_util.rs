pub mod oneshot {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Canceled;

    impl std::fmt::Display for Canceled {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("oneshot sender dropped")
        }
    }

    impl std::error::Error for Canceled {}

    struct Shared<T> {
        value: Option<T>,
        closed: bool,
        waker: Option<Waker>,
    }

    pub struct Sender<T> {
        shared: Arc<Mutex<Shared<T>>>,
        sent: bool,
    }

    pub struct Receiver<T> {
        shared: Arc<Mutex<Shared<T>>>,
    }

    pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
        let shared = Arc::new(Mutex::new(Shared {
            value: None,
            closed: false,
            waker: None,
        }));
        (
            Sender {
                shared: Arc::clone(&shared),
                sent: false,
            },
            Receiver { shared },
        )
    }

    impl<T> Sender<T> {
        pub fn send(mut self, val: T) -> Result<(), T> {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if guard.closed {
                return Err(val);
            }
            guard.value = Some(val);
            self.sent = true;
            if let Some(waker) = guard.waker.take() {
                drop(guard);
                waker.wake();
            }
            Ok(())
        }
    }

    impl<T> Drop for Sender<T> {
        fn drop(&mut self) {
            if self.sent {
                return;
            }
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.closed = true;
            if let Some(waker) = guard.waker.take() {
                drop(guard);
                waker.wake();
            }
        }
    }

    impl<T> Future for Receiver<T> {
        type Output = Result<T, Canceled>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(val) = guard.value.take() {
                Poll::Ready(Ok(val))
            } else if guard.closed {
                Poll::Ready(Err(Canceled))
            } else {
                guard.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    impl<T> Drop for Receiver<T> {
        fn drop(&mut self) {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.closed = true;
            guard.waker = None;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::task::{RawWaker, RawWakerVTable};

        fn flag_waker(flag: &Arc<AtomicBool>) -> Waker {
            unsafe fn clone(ptr: *const ()) -> RawWaker {
                let arc = Arc::from_raw(ptr as *const AtomicBool);
                let cloned = Arc::clone(&arc);
                std::mem::forget(arc);
                RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)
            }
            unsafe fn wake(ptr: *const ()) {
                let arc = Arc::from_raw(ptr as *const AtomicBool);
                arc.store(true, Ordering::Release);
            }
            unsafe fn wake_by_ref(ptr: *const ()) {
                let arc = Arc::from_raw(ptr as *const AtomicBool);
                arc.store(true, Ordering::Release);
                std::mem::forget(arc);
            }
            unsafe fn drop_waker(ptr: *const ()) {
                drop(Arc::from_raw(ptr as *const AtomicBool));
            }
            static VTABLE: RawWakerVTable =
                RawWakerVTable::new(clone, wake, wake_by_ref, drop_waker);
            let cloned = Arc::clone(flag);
            unsafe { Waker::from_raw(RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)) }
        }

        #[test]
        fn send_before_poll_returns_ready() {
            let (tx, mut rx) = channel::<i32>();
            assert!(tx.send(42).is_ok());
            let flag = Arc::new(AtomicBool::new(false));
            let waker = flag_waker(&flag);
            let mut cx = Context::from_waker(&waker);
            assert_eq!(Pin::new(&mut rx).poll(&mut cx), Poll::Ready(Ok(42)));
        }

        #[test]
        fn poll_before_send_wakes_and_receives() {
            let (tx, mut rx) = channel::<&'static str>();
            let flag = Arc::new(AtomicBool::new(false));
            let waker = flag_waker(&flag);
            let mut cx = Context::from_waker(&waker);
            assert_eq!(Pin::new(&mut rx).poll(&mut cx), Poll::Pending);
            assert!(!flag.load(Ordering::Acquire));

            assert!(tx.send("hello").is_ok());
            assert!(flag.load(Ordering::Acquire));
            assert_eq!(Pin::new(&mut rx).poll(&mut cx), Poll::Ready(Ok("hello")));
        }

        #[test]
        fn dropped_sender_cancels_receiver() {
            let (tx, mut rx) = channel::<i32>();
            let flag = Arc::new(AtomicBool::new(false));
            let waker = flag_waker(&flag);
            let mut cx = Context::from_waker(&waker);
            assert_eq!(Pin::new(&mut rx).poll(&mut cx), Poll::Pending);

            drop(tx);
            assert!(flag.load(Ordering::Acquire));
            assert_eq!(Pin::new(&mut rx).poll(&mut cx), Poll::Ready(Err(Canceled)));
        }
    }
}

use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::Poll;

use async_unix::Handle;
use time_ns::Span;

pub const ATTEMPT_DELAY: Span = Span::milliseconds(250);

pub fn interleave(addrs: &[SocketAddr]) -> Vec<SocketAddr> {
    let first_v6 = addrs.first().is_some_and(SocketAddr::is_ipv6);
    let (a, b): (Vec<SocketAddr>, Vec<SocketAddr>) =
        addrs.iter().partition(|x| x.is_ipv6() == first_v6);
    let mut out = Vec::with_capacity(addrs.len());
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

type Attempt<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + 'a>>;

pub async fn staggered<'a, T, E, F, Fut>(
    h: &Handle,
    addrs: &[SocketAddr],
    delay: Span,
    mut attempt: F,
) -> Option<Result<(T, SocketAddr), E>>
where
    F: FnMut(SocketAddr) -> Fut,
    Fut: Future<Output = Result<T, E>> + 'a,
{
    if addrs.is_empty() {
        return None;
    }
    let ts = h.time_source();
    let mut live: Vec<(SocketAddr, Attempt<'a, T, E>)> = Vec::new();
    let mut next = 0;
    let mut last = None;
    let mut kick = true;
    let mut timer = Box::pin(ts.after(delay));
    let r = poll_fn(|cx| {
        loop {
            if next < addrs.len() && (kick || timer.as_mut().poll(cx).is_ready()) {
                let a = addrs[next];
                next += 1;
                live.push((a, Box::pin(attempt(a))));
                timer = Box::pin(ts.after(delay));
            }
            kick = false;
            let mut i = 0;
            while i < live.len() {
                match live[i].1.as_mut().poll(cx) {
                    Poll::Ready(Ok(t)) => return Poll::Ready(Ok((t, live[i].0))),
                    Poll::Ready(Err(e)) => {
                        drop(live.swap_remove(i));
                        last = Some(e);
                        kick = true;
                    }
                    Poll::Pending => i += 1,
                }
            }
            if live.is_empty() && next == addrs.len() {
                return Poll::Ready(Err(last.take().expect("every attempt failed")));
            }
            if kick || (next < addrs.len() && timer.as_mut().poll(cx).is_ready()) {
                continue;
            }
            return Poll::Pending;
        }
    })
    .await;
    Some(r)
}

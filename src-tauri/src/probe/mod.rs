//! 探测引擎：预检（T13）、自研 DNS 客户端、延迟/抖动/丢包、Tracert、LibreSpeed 测速（T17）。

use std::future::Future;
use std::pin::Pin;

pub mod dns;
pub mod latency;
pub mod precheck;
pub mod speed;
pub mod traceroute;

/// 并发等待一组 future，按输入顺序返回结果（不引入 futures 依赖）。
pub async fn join_all<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let count = futures.len();
    let mut pending_futures: Vec<Option<Pin<Box<F>>>> = futures
        .into_iter()
        .map(|future| Some(Box::pin(future)))
        .collect();
    let mut outputs: Vec<Option<F::Output>> = (0..count).map(|_| None).collect();
    std::future::poll_fn(|context| {
        let mut pending = false;
        for (index, slot) in pending_futures.iter_mut().enumerate() {
            if outputs[index].is_some() {
                continue;
            }
            let Some(future) = slot.as_mut() else {
                continue;
            };
            match future.as_mut().poll(context) {
                std::task::Poll::Ready(value) => {
                    *slot = None;
                    outputs[index] = Some(value);
                }
                std::task::Poll::Pending => pending = true,
            }
        }
        if pending {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    outputs
        .into_iter()
        .map(|value| value.expect("join_all 全部完成"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn join_all_preserves_input_order() {
        let futures: Vec<Pin<Box<dyn Future<Output = u32>>>> = vec![
            Box::pin(async { 1u32 }),
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                2u32
            }),
            Box::pin(async { 3u32 }),
        ];
        assert_eq!(join_all(futures).await, vec![1, 2, 3]);
        assert!(join_all(Vec::<std::future::Ready<u8>>::new())
            .await
            .is_empty());
    }
}

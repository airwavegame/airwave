use tokio::sync::{mpsc, oneshot};

#[derive(Debug)]
pub struct JobQueue<Q, A> {
  job_in: mpsc::UnboundedReceiver<JobReq<Q, A>>,
}

impl<Q, A> JobQueue<Q, A> {
  pub fn new(job_in: mpsc::UnboundedReceiver<JobReq<Q, A>>) -> Self {
    Self { job_in }
  }

  pub async fn recv(&mut self) -> Option<JobReq<Q, A>> {
    self.job_in.recv().await
  }
}

#[derive(Debug)]
pub struct JobReq<Q, A> {
  req: Q,
  callback: oneshot::Sender<A>,
}

impl<Q, A> JobReq<Q, A>
where
  A: core::fmt::Debug,
{
  pub fn send(req: Q, sender: &mpsc::UnboundedSender<Self>) -> JobRes<A> {
    let (callback, receiver) = oneshot::channel();

    let job_req = Self { req, callback };
    let _ = sender.send(job_req);

    JobRes { receiver }
  }

  pub fn reply(self, res: A) {
    if self.callback.send(res).is_err() {
      bevy::log::error!("failed to send callback reply");
    }
  }

  pub fn req(&self) -> &Q {
    &self.req
  }
}

#[derive(Debug)]
pub struct JobRes<A> {
  receiver: oneshot::Receiver<A>,
}

impl<A> JobRes<A> {
  pub async fn recv(self) -> Result<A, oneshot::error::RecvError> {
    self.receiver.await
  }

  pub fn try_recv(&mut self) -> Result<A, oneshot::error::TryRecvError> {
    self.receiver.try_recv()
  }
}

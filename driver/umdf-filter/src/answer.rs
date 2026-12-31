use crate::raw::LiveDevice;

/// Windows refused to save something. Holds its status code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotSaved(pub i32);

/// A device's answer to a request, borrowed while [`Filter::on_answer`](crate::Filter::on_answer)
/// runs.
#[derive(Debug)]
pub struct Answer<'a> {
    buffer: &'a mut [u8],
    /// The length to report. Can be larger than the buffer if the device said so.
    len: usize,
    /// `None` only in tests.
    device: Option<LiveDevice<'a>>,
}

impl<'a> Answer<'a> {
    pub(crate) fn new(buffer: &'a mut [u8], len: usize) -> Self {
        Self {
            buffer,
            len,
            device: None,
        }
    }

    pub(crate) fn with_device(mut self, device: LiveDevice<'a>) -> Self {
        self.device = Some(device);
        self
    }

    /// Saves the bytes the device filled in to the registry, under this driver's own key for the
    /// device. That is `Device Parameters\<service name>`, where the name is the one in the setup
    /// file's `UmdfService` line. The setup file has to create the key.
    ///
    /// # Errors
    /// If the key doesn't exist, or Windows refuses for another reason.
    pub fn save_as(&self, name: &str) -> Result<(), NotSaved> {
        const STATUS_NO_SUCH_DEVICE: i32 = 0xC000_000E_u32.cast_signed();
        let device = self
            .device
            .as_ref()
            .ok_or(NotSaved(STATUS_NO_SUCH_DEVICE))?;
        device.save(name, self.bytes()).map_err(NotSaved)
    }

    /// The bytes the device filled in.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.buffer[..self.len.min(self.buffer.len())]
    }

    /// The bytes the device filled in, to change in place.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        let len = self.len.min(self.buffer.len());
        &mut self.buffer[..len]
    }

    /// Whether the device reported more bytes than fit in the buffer.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.len > self.buffer.len()
    }

    /// The most bytes the answer can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.buffer.len()
    }

    /// Replaces the whole answer. Returns false and changes nothing if it does not fit.
    #[must_use]
    pub fn replace(&mut self, new: &[u8]) -> bool {
        let Some(target) = self.buffer.get_mut(..new.len()) else {
            return false;
        };
        target.copy_from_slice(new);
        self.len = new.len();
        true
    }

    pub(crate) fn reported_len(&self) -> usize {
        self.len
    }
}

#[cfg(test)]
mod tests {
    use super::Answer;

    #[test]
    fn shows_only_filled_bytes() {
        let mut b = [1, 2, 3, 4];
        let mut a = Answer::new(&mut b, 2);
        assert_eq!(
            (a.bytes(), a.capacity(), a.is_truncated()),
            (&[1, 2][..], 4, false)
        );
        a.bytes_mut()[0] = 9;
        assert_eq!((a.bytes(), a.reported_len()), (&[9, 2][..], 2));
    }

    #[test]
    fn length_larger_than_buffer_is_safe() {
        let mut b = [1, 2];
        let mut a = Answer::new(&mut b, 100);
        assert!(a.is_truncated());
        assert_eq!(a.bytes(), [1, 2]);
        assert_eq!(a.bytes_mut().len(), 2);
        assert_eq!(a.reported_len(), 100);
    }

    #[test]
    fn replace_fits_or_changes_nothing() {
        let mut b = [1, 2, 3];
        let mut a = Answer::new(&mut b, 1);
        assert!(!a.replace(&[7; 4]));
        assert_eq!((a.bytes(), a.reported_len()), (&[1][..], 1));
        assert!(a.replace(&[7, 8, 9]));
        assert_eq!((a.bytes(), a.reported_len()), (&[7, 8, 9][..], 3));
        assert!(a.replace(&[]));
        assert_eq!(a.reported_len(), 0);
    }

    #[test]
    fn saving_needs_a_device() {
        assert!(Answer::new(&mut [1], 1).save_as("x").is_err());
    }

    #[test]
    fn empty_buffer() {
        let mut a = Answer::new(&mut [], 0);
        assert!(a.bytes().is_empty() && a.bytes_mut().is_empty() && !a.replace(&[1]));
    }
}

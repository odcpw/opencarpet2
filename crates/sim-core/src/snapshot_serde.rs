//! Portable serde helpers for fixed-size source records.

pub(crate) mod array {
    use serde::{
        Deserialize, Deserializer, Serialize, Serializer,
        de::{Error, SeqAccess, Visitor},
    };
    use std::{fmt, marker::PhantomData};

    pub(crate) fn serialize<T: Serialize, S: Serializer, const N: usize>(
        value: &[T; N],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_slice().serialize(serializer)
    }

    pub(crate) fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>, const N: usize>(
        deserializer: D,
    ) -> Result<[T; N], D::Error> {
        struct FixedVisitor<T, const N: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for FixedVisitor<T, N> {
            type Value = [T; N];

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "an array of exactly {N} entries")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                if let Some(size) = seq.size_hint()
                    && size != N
                {
                    return Err(A::Error::invalid_length(size, &self));
                }
                let mut values = Vec::with_capacity(N);
                for index in 0..N {
                    values.push(
                        seq.next_element()?
                            .ok_or_else(|| A::Error::invalid_length(index, &self))?,
                    );
                }
                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(A::Error::invalid_length(N + 1, &self));
                }
                values
                    .try_into()
                    .map_err(|_| A::Error::custom("fixed array length mismatch"))
            }
        }
        deserializer.deserialize_seq(FixedVisitor::<T, N>(PhantomData))
    }
}

#[cfg(test)]
#[path = "snapshot_serde_tests.rs"]
mod tests;

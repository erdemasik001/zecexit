//! Key and address derivation: ZIP 32 account 0 of a 24-word BIP-39 mnemonic.

use bip0039::{Count, English, Mnemonic};
use secrecy::{ExposeSecret, SecretString, SecretVec};
use zcash_keys::{
    address::{TransparentReceiver, UnifiedAddress},
    encoding::AddressCodec,
    keys::{UnifiedAddressRequest, UnifiedFullViewingKey, UnifiedSpendingKey},
};
use zcash_transparent::address::TransparentAddress;

use crate::{Addresses, Error, Network, Result};

pub(crate) fn generate_mnemonic() -> SecretString {
    SecretString::new(
        Mnemonic::<English>::generate(Count::Words24)
            .phrase()
            .to_string(),
    )
}

pub(crate) fn seed(mnemonic: &SecretString) -> Result<SecretVec<u8>> {
    let mnemonic = Mnemonic::<English>::from_phrase(mnemonic.expose_secret().trim())
        // The error is not passed on: it could describe the phrase.
        .map_err(|_| Error::Storage("the seed file does not hold a valid mnemonic".into()))?;
    Ok(SecretVec::new(mnemonic.to_seed("").to_vec()))
}

pub(crate) fn spending_key(network: Network, seed: &SecretVec<u8>) -> Result<UnifiedSpendingKey> {
    UnifiedSpendingKey::from_seed(
        &network.params(),
        seed.expose_secret(),
        zip32::AccountId::ZERO,
    )
    .map_err(Error::wallet)
}

/// The account's two receiving addresses, both taken from its default unified address. That is
/// the address the wallet database registers, so funds sent to either one are detected.
///
/// The unified address we hand out holds only the Orchard-protocol receiver, which receives into
/// the Ironwood pool. It omits Sapling, which is closed to deposits since NU8, and the
/// transparent receiver, which would publicly link the two addresses.
pub(crate) fn addresses(network: Network, ufvk: &UnifiedFullViewingKey) -> Result<Addresses> {
    let (default_address, _) = ufvk
        .default_address(UnifiedAddressRequest::AllAvailableKeys)
        .map_err(Error::wallet)?;
    let orchard = default_address
        .orchard()
        .ok_or_else(|| Error::InvalidInput("the viewing key has no Orchard component".into()))?;
    let unified = UnifiedAddress::from_receivers(Some(*orchard), None, None, None, None)
        .ok_or_else(|| Error::Wallet("cannot build a unified address".into()))?;
    let transparent = default_address
        .transparent()
        .and_then(TransparentReceiver::legacy)
        .ok_or_else(|| {
            Error::InvalidInput("the viewing key has no transparent component".into())
        })?;
    Ok(Addresses {
        unified: unified.encode(&network.params()),
        transparent: transparent.encode(&network.params()),
    })
}

pub(crate) fn decode_transparent(network: Network, address: &str) -> Result<TransparentAddress> {
    TransparentAddress::decode(&network.params(), address).map_err(|_| {
        Error::InvalidInput(format!(
            "not a transparent address of the \"{network}\" network: {address}"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The all-zero-entropy BIP-39 test vector. Public: never send funds to it.
    const TEST_MNEMONIC: &str = "abandon abandon abandon abandon abandon abandon abandon abandon \
         abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon \
         abandon abandon abandon abandon art";

    fn derive(network: Network) -> Addresses {
        let seed = seed(&SecretString::new(TEST_MNEMONIC.into())).unwrap();
        let usk = spending_key(network, &seed).unwrap();
        addresses(network, &usk.to_unified_full_viewing_key()).unwrap()
    }

    // The expected values below come from zcash-devtool at commit 952200c:
    //
    //   zcash-devtool wallet derive-address --network test --mnemonic "<TEST_MNEMONIC>"
    //
    // prints the transparent address and the default unified address with all receivers. Then
    //
    //   zcash-devtool inspect <that unified address>
    //
    // lists its receivers. The "Orchard" one is the unified address expected here. The mainnet
    // values use `--network main`.

    #[test]
    fn testnet_addresses_match_zcash_devtool() {
        let addresses = derive(Network::Test);
        assert_eq!(addresses.transparent, "tmBsTi2xWTjUdEXnuTceL7fecEQKeWaPDJd");
        assert_eq!(
            addresses.unified,
            "utest1sncndplmjvr6mfwtlevyugt95ywzr46f8yesvyvjgzyq5zj2nel3u8whfcuccz37wz4jjkn5pgszs\
             n74fjc9s2gkrqfjw6l6hsh42cfg"
        );
    }

    #[test]
    fn mainnet_addresses_match_zcash_devtool() {
        let addresses = derive(Network::Main);
        assert_eq!(addresses.transparent, "t1dUDJ62ANtmebE8drFg7g2MWYwXHQ6Xu3F");
        assert_eq!(
            addresses.unified,
            "u1gsqvqxx6lmmqg05uvx57gjdg5j3a54nxw09z4vq4z0yp7dfdcjrqk5wq64quwzrufmujd5e8xu5jn7cyewjaptxc8lsqwa2lk559u4cd"
        );
    }

    #[test]
    fn generated_mnemonics_have_24_words_and_differ() {
        let (a, b) = (generate_mnemonic(), generate_mnemonic());
        assert_eq!(a.expose_secret().split_whitespace().count(), 24);
        assert_ne!(a.expose_secret(), b.expose_secret());
        assert!(seed(&a).is_ok());
    }

    #[test]
    fn rejects_transparent_addresses_of_the_other_network() {
        let main = derive(Network::Main).transparent;
        assert!(decode_transparent(Network::Main, &main).is_ok());
        assert!(decode_transparent(Network::Test, &main).is_err());
        assert!(decode_transparent(Network::Test, &derive(Network::Test).unified).is_err());
    }
}

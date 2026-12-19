//! The stand-in that plays every card issuer, for a local trial of virtual cards (ADR-0079): an
//! API and a worker started with `BRAGNAN_CARD_ISSUERS_URL` set to the address printed here make
//! their cards here, with the credentials of `bragnan_cards::testing` (`privacy-test-key`…).
//! Nothing is paid; the numbers are test numbers.
//!
//! `cargo run -p bragnan-cards --features testing --example stand_in -- 127.0.0.1:18299`

use bragnan_cards::testing::StandIn;

#[tokio::main]
async fn main() {
    let addr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:18299".to_owned());
    let stand_in = StandIn::start_on(&addr).await;
    println!("card issuers at {}", stand_in.url);
    // Qonto's sign-in page sends the browser straight back with a code, as if the person allowed.
    tokio::signal::ctrl_c().await.ok();
}

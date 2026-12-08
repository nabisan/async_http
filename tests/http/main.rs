mod client;
mod common;
mod encode;
mod eyeballs;
mod malformed;
mod parse;
mod random;
mod server;

use client::{connection_outcomes, keep_alive_over_tcp_and_tls};
use encode::{get_and_post_bytes, refuses_before_writing, secret_never_in_debug, url_forms};
use eyeballs::{connect_any_falls_back, staggered_attempts};
use malformed::{bounds_from_the_head, each_malformed_case};
use parse::{every_cut_parses_the_same, framings, head_method_has_no_body, versions_and_reasons};
use random::{random_bytes_never_panic, random_framings_parse_back};

expect_test::main!(
    get_and_post_bytes,
    refuses_before_writing,
    secret_never_in_debug,
    url_forms,
    framings,
    head_method_has_no_body,
    versions_and_reasons,
    every_cut_parses_the_same,
    each_malformed_case,
    bounds_from_the_head,
    random_framings_parse_back,
    random_bytes_never_panic,
    keep_alive_over_tcp_and_tls,
    connection_outcomes,
    staggered_attempts,
    connect_any_falls_back,
);

fn main() {
    let sys = jiff::tz::TimeZone::system();
    println!("system: {:?}", sys.iana_name());
    for id in ["Asia/Seoul", "America/New_York", "Europe/London"] {
        match jiff::tz::TimeZone::get(id) {
            Ok(tz) => println!("{id}: ok, now {}", jiff::Timestamp::now().to_zoned(tz)),
            Err(e) => println!("{id}: ERR {e}"),
        }
    }
}

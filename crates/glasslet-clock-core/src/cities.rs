//! The world clock's built-in cities (CLOCK-DESIGN §3.1): English, Korean
//! (common usage, 국립국어원 표기 where it is settled), country and IANA
//! zone. A zone that is not here can be typed as its IANA id.

use glasslet_num::to_int;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct City {
    pub en: &'static str,
    pub ko: &'static str,
    pub country_en: &'static str,
    pub country_ko: &'static str,
    pub tz: &'static str,
}

macro_rules! cities {
    ($( ($en:literal, $ko:literal, $cen:literal, $cko:literal, $tz:literal) ),* $(,)?) => {
        &[ $( City { en: $en, ko: $ko, country_en: $cen, country_ko: $cko, tz: $tz } ),* ]
    };
}

/// Sorted by English name.
pub const CITIES: &[City] = cities![
    (
        "Abu Dhabi",
        "아부다비",
        "United Arab Emirates",
        "아랍에미리트",
        "Asia/Dubai"
    ),
    ("Abuja", "아부자", "Nigeria", "나이지리아", "Africa/Lagos"),
    ("Accra", "아크라", "Ghana", "가나", "Africa/Accra"),
    (
        "Addis Ababa",
        "아디스아바바",
        "Ethiopia",
        "에티오피아",
        "Africa/Addis_Ababa"
    ),
    (
        "Adelaide",
        "애들레이드",
        "Australia",
        "오스트레일리아",
        "Australia/Adelaide"
    ),
    ("Algiers", "알제", "Algeria", "알제리", "Africa/Algiers"),
    (
        "Almaty",
        "알마티",
        "Kazakhstan",
        "카자흐스탄",
        "Asia/Almaty"
    ),
    ("Amman", "암만", "Jordan", "요르단", "Asia/Amman"),
    (
        "Amsterdam",
        "암스테르담",
        "Netherlands",
        "네덜란드",
        "Europe/Amsterdam"
    ),
    (
        "Anchorage",
        "앵커리지",
        "United States",
        "미국",
        "America/Anchorage"
    ),
    ("Ankara", "앙카라", "Turkey", "튀르키예", "Europe/Istanbul"),
    (
        "Antananarivo",
        "안타나나리보",
        "Madagascar",
        "마다가스카르",
        "Indian/Antananarivo"
    ),
    ("Apia", "아피아", "Samoa", "사모아", "Pacific/Apia"),
    (
        "Astana",
        "아스타나",
        "Kazakhstan",
        "카자흐스탄",
        "Asia/Almaty"
    ),
    (
        "Asunción",
        "아순시온",
        "Paraguay",
        "파라과이",
        "America/Asuncion"
    ),
    ("Athens", "아테네", "Greece", "그리스", "Europe/Athens"),
    (
        "Atlanta",
        "애틀랜타",
        "United States",
        "미국",
        "America/New_York"
    ),
    (
        "Auckland",
        "오클랜드",
        "New Zealand",
        "뉴질랜드",
        "Pacific/Auckland"
    ),
    ("Baghdad", "바그다드", "Iraq", "이라크", "Asia/Baghdad"),
    ("Baku", "바쿠", "Azerbaijan", "아제르바이잔", "Asia/Baku"),
    ("Bangkok", "방콕", "Thailand", "태국", "Asia/Bangkok"),
    (
        "Barcelona",
        "바르셀로나",
        "Spain",
        "스페인",
        "Europe/Madrid"
    ),
    ("Beijing", "베이징", "China", "중국", "Asia/Shanghai"),
    ("Beirut", "베이루트", "Lebanon", "레바논", "Asia/Beirut"),
    (
        "Belgrade",
        "베오그라드",
        "Serbia",
        "세르비아",
        "Europe/Belgrade"
    ),
    ("Bengaluru", "벵갈루루", "India", "인도", "Asia/Kolkata"),
    ("Berlin", "베를린", "Germany", "독일", "Europe/Berlin"),
    ("Bogotá", "보고타", "Colombia", "콜롬비아", "America/Bogota"),
    (
        "Boston",
        "보스턴",
        "United States",
        "미국",
        "America/New_York"
    ),
    (
        "Brasília",
        "브라질리아",
        "Brazil",
        "브라질",
        "America/Sao_Paulo"
    ),
    (
        "Bratislava",
        "브라티슬라바",
        "Slovakia",
        "슬로바키아",
        "Europe/Bratislava"
    ),
    (
        "Brisbane",
        "브리즈번",
        "Australia",
        "오스트레일리아",
        "Australia/Brisbane"
    ),
    ("Brussels", "브뤼셀", "Belgium", "벨기에", "Europe/Brussels"),
    (
        "Bucharest",
        "부쿠레슈티",
        "Romania",
        "루마니아",
        "Europe/Bucharest"
    ),
    (
        "Budapest",
        "부다페스트",
        "Hungary",
        "헝가리",
        "Europe/Budapest"
    ),
    (
        "Buenos Aires",
        "부에노스아이레스",
        "Argentina",
        "아르헨티나",
        "America/Argentina/Buenos_Aires"
    ),
    ("Busan", "부산", "South Korea", "대한민국", "Asia/Seoul"),
    ("Cairo", "카이로", "Egypt", "이집트", "Africa/Cairo"),
    ("Calgary", "캘거리", "Canada", "캐나다", "America/Edmonton"),
    (
        "Canberra",
        "캔버라",
        "Australia",
        "오스트레일리아",
        "Australia/Sydney"
    ),
    (
        "Cape Town",
        "케이프타운",
        "South Africa",
        "남아프리카 공화국",
        "Africa/Johannesburg"
    ),
    (
        "Caracas",
        "카라카스",
        "Venezuela",
        "베네수엘라",
        "America/Caracas"
    ),
    (
        "Casablanca",
        "카사블랑카",
        "Morocco",
        "모로코",
        "Africa/Casablanca"
    ),
    (
        "Chatham Islands",
        "채텀 제도",
        "New Zealand",
        "뉴질랜드",
        "Pacific/Chatham"
    ),
    ("Chengdu", "청두", "China", "중국", "Asia/Shanghai"),
    ("Chennai", "첸나이", "India", "인도", "Asia/Kolkata"),
    (
        "Chicago",
        "시카고",
        "United States",
        "미국",
        "America/Chicago"
    ),
    (
        "Chișinău",
        "키시너우",
        "Moldova",
        "몰도바",
        "Europe/Chisinau"
    ),
    ("Colombo", "콜롬보", "Sri Lanka", "스리랑카", "Asia/Colombo"),
    (
        "Copenhagen",
        "코펜하겐",
        "Denmark",
        "덴마크",
        "Europe/Copenhagen"
    ),
    ("Da Nang", "다낭", "Vietnam", "베트남", "Asia/Ho_Chi_Minh"),
    ("Daegu", "대구", "South Korea", "대한민국", "Asia/Seoul"),
    ("Daejeon", "대전", "South Korea", "대한민국", "Asia/Seoul"),
    ("Dakar", "다카르", "Senegal", "세네갈", "Africa/Dakar"),
    (
        "Dallas",
        "댈러스",
        "United States",
        "미국",
        "America/Chicago"
    ),
    ("Damascus", "다마스쿠스", "Syria", "시리아", "Asia/Damascus"),
    (
        "Dar es Salaam",
        "다르에스살람",
        "Tanzania",
        "탄자니아",
        "Africa/Dar_es_Salaam"
    ),
    (
        "Darwin",
        "다윈",
        "Australia",
        "오스트레일리아",
        "Australia/Darwin"
    ),
    ("Delhi", "델리", "India", "인도", "Asia/Kolkata"),
    ("Denver", "덴버", "United States", "미국", "America/Denver"),
    ("Dhaka", "다카", "Bangladesh", "방글라데시", "Asia/Dhaka"),
    ("Doha", "도하", "Qatar", "카타르", "Asia/Qatar"),
    (
        "Dubai",
        "두바이",
        "United Arab Emirates",
        "아랍에미리트",
        "Asia/Dubai"
    ),
    ("Dublin", "더블린", "Ireland", "아일랜드", "Europe/Dublin"),
    (
        "Dushanbe",
        "두샨베",
        "Tajikistan",
        "타지키스탄",
        "Asia/Dushanbe"
    ),
    (
        "Edinburgh",
        "에든버러",
        "United Kingdom",
        "영국",
        "Europe/London"
    ),
    (
        "Edmonton",
        "에드먼턴",
        "Canada",
        "캐나다",
        "America/Edmonton"
    ),
    (
        "Eucla",
        "유클라",
        "Australia",
        "오스트레일리아",
        "Australia/Eucla"
    ),
    ("Fiji", "피지", "Fiji", "피지", "Pacific/Fiji"),
    (
        "Frankfurt",
        "프랑크푸르트",
        "Germany",
        "독일",
        "Europe/Berlin"
    ),
    ("Fukuoka", "후쿠오카", "Japan", "일본", "Asia/Tokyo"),
    ("Geneva", "제네바", "Switzerland", "스위스", "Europe/Zurich"),
    (
        "Guadalajara",
        "과달라하라",
        "Mexico",
        "멕시코",
        "America/Mexico_City"
    ),
    ("Guam", "괌", "United States", "미국", "Pacific/Guam"),
    ("Guangzhou", "광저우", "China", "중국", "Asia/Shanghai"),
    (
        "Guatemala City",
        "과테말라시티",
        "Guatemala",
        "과테말라",
        "America/Guatemala"
    ),
    ("Gwangju", "광주", "South Korea", "대한민국", "Asia/Seoul"),
    ("Halifax", "핼리팩스", "Canada", "캐나다", "America/Halifax"),
    ("Hamburg", "함부르크", "Germany", "독일", "Europe/Berlin"),
    ("Hanoi", "하노이", "Vietnam", "베트남", "Asia/Ho_Chi_Minh"),
    ("Havana", "아바나", "Cuba", "쿠바", "America/Havana"),
    ("Helsinki", "헬싱키", "Finland", "핀란드", "Europe/Helsinki"),
    (
        "Ho Chi Minh City",
        "호찌민",
        "Vietnam",
        "베트남",
        "Asia/Ho_Chi_Minh"
    ),
    ("Hong Kong", "홍콩", "China", "중국", "Asia/Hong_Kong"),
    (
        "Honolulu",
        "호놀룰루",
        "United States",
        "미국",
        "Pacific/Honolulu"
    ),
    (
        "Houston",
        "휴스턴",
        "United States",
        "미국",
        "America/Chicago"
    ),
    ("Incheon", "인천", "South Korea", "대한민국", "Asia/Seoul"),
    (
        "Islamabad",
        "이슬라마바드",
        "Pakistan",
        "파키스탄",
        "Asia/Karachi"
    ),
    (
        "Istanbul",
        "이스탄불",
        "Turkey",
        "튀르키예",
        "Europe/Istanbul"
    ),
    (
        "Jakarta",
        "자카르타",
        "Indonesia",
        "인도네시아",
        "Asia/Jakarta"
    ),
    (
        "Jeddah",
        "제다",
        "Saudi Arabia",
        "사우디아라비아",
        "Asia/Riyadh"
    ),
    ("Jeju", "제주", "South Korea", "대한민국", "Asia/Seoul"),
    (
        "Jerusalem",
        "예루살렘",
        "Israel",
        "이스라엘",
        "Asia/Jerusalem"
    ),
    (
        "Johannesburg",
        "요하네스버그",
        "South Africa",
        "남아프리카 공화국",
        "Africa/Johannesburg"
    ),
    ("Kabul", "카불", "Afghanistan", "아프가니스탄", "Asia/Kabul"),
    ("Kampala", "캄팔라", "Uganda", "우간다", "Africa/Kampala"),
    ("Karachi", "카라치", "Pakistan", "파키스탄", "Asia/Karachi"),
    ("Kathmandu", "카트만두", "Nepal", "네팔", "Asia/Kathmandu"),
    ("Khartoum", "하르툼", "Sudan", "수단", "Africa/Khartoum"),
    (
        "Kinshasa",
        "킨샤사",
        "DR Congo",
        "콩고 민주 공화국",
        "Africa/Kinshasa"
    ),
    (
        "Kiritimati",
        "키리티마티",
        "Kiribati",
        "키리바시",
        "Pacific/Kiritimati"
    ),
    ("Kolkata", "콜카타", "India", "인도", "Asia/Kolkata"),
    (
        "Kuala Lumpur",
        "쿠알라룸푸르",
        "Malaysia",
        "말레이시아",
        "Asia/Kuala_Lumpur"
    ),
    (
        "Kuwait City",
        "쿠웨이트시티",
        "Kuwait",
        "쿠웨이트",
        "Asia/Kuwait"
    ),
    ("Kyiv", "키이우", "Ukraine", "우크라이나", "Europe/Kyiv"),
    ("Kyoto", "교토", "Japan", "일본", "Asia/Tokyo"),
    ("La Paz", "라파스", "Bolivia", "볼리비아", "America/La_Paz"),
    ("Lagos", "라고스", "Nigeria", "나이지리아", "Africa/Lagos"),
    ("Lahore", "라호르", "Pakistan", "파키스탄", "Asia/Karachi"),
    (
        "Las Vegas",
        "라스베이거스",
        "United States",
        "미국",
        "America/Los_Angeles"
    ),
    ("Lima", "리마", "Peru", "페루", "America/Lima"),
    ("Lisbon", "리스본", "Portugal", "포르투갈", "Europe/Lisbon"),
    (
        "Ljubljana",
        "류블랴나",
        "Slovenia",
        "슬로베니아",
        "Europe/Ljubljana"
    ),
    ("London", "런던", "United Kingdom", "영국", "Europe/London"),
    (
        "Lord Howe Island",
        "로드하우섬",
        "Australia",
        "오스트레일리아",
        "Australia/Lord_Howe"
    ),
    (
        "Los Angeles",
        "로스앤젤레스",
        "United States",
        "미국",
        "America/Los_Angeles"
    ),
    ("Luanda", "루안다", "Angola", "앙골라", "Africa/Luanda"),
    (
        "Luxembourg",
        "룩셈부르크",
        "Luxembourg",
        "룩셈부르크",
        "Europe/Luxembourg"
    ),
    ("Lyon", "리옹", "France", "프랑스", "Europe/Paris"),
    ("Macau", "마카오", "China", "중국", "Asia/Macau"),
    ("Madrid", "마드리드", "Spain", "스페인", "Europe/Madrid"),
    ("Malé", "말레", "Maldives", "몰디브", "Indian/Maldives"),
    (
        "Managua",
        "마나과",
        "Nicaragua",
        "니카라과",
        "America/Managua"
    ),
    ("Manila", "마닐라", "Philippines", "필리핀", "Asia/Manila"),
    (
        "Marquesas Islands",
        "마르키즈 제도",
        "France",
        "프랑스",
        "Pacific/Marquesas"
    ),
    (
        "Mecca",
        "메카",
        "Saudi Arabia",
        "사우디아라비아",
        "Asia/Riyadh"
    ),
    (
        "Melbourne",
        "멜버른",
        "Australia",
        "오스트레일리아",
        "Australia/Melbourne"
    ),
    (
        "Mexico City",
        "멕시코시티",
        "Mexico",
        "멕시코",
        "America/Mexico_City"
    ),
    (
        "Miami",
        "마이애미",
        "United States",
        "미국",
        "America/New_York"
    ),
    ("Milan", "밀라노", "Italy", "이탈리아", "Europe/Rome"),
    ("Minsk", "민스크", "Belarus", "벨라루스", "Europe/Minsk"),
    (
        "Monterrey",
        "몬테레이",
        "Mexico",
        "멕시코",
        "America/Monterrey"
    ),
    (
        "Montevideo",
        "몬테비데오",
        "Uruguay",
        "우루과이",
        "America/Montevideo"
    ),
    (
        "Montreal",
        "몬트리올",
        "Canada",
        "캐나다",
        "America/Toronto"
    ),
    ("Moscow", "모스크바", "Russia", "러시아", "Europe/Moscow"),
    ("Mumbai", "뭄바이", "India", "인도", "Asia/Kolkata"),
    ("Munich", "뮌헨", "Germany", "독일", "Europe/Berlin"),
    ("Muscat", "무스카트", "Oman", "오만", "Asia/Muscat"),
    ("Nagoya", "나고야", "Japan", "일본", "Asia/Tokyo"),
    ("Nairobi", "나이로비", "Kenya", "케냐", "Africa/Nairobi"),
    (
        "New Orleans",
        "뉴올리언스",
        "United States",
        "미국",
        "America/Chicago"
    ),
    (
        "New York",
        "뉴욕",
        "United States",
        "미국",
        "America/New_York"
    ),
    (
        "Nouméa",
        "누메아",
        "New Caledonia",
        "뉴칼레도니아",
        "Pacific/Noumea"
    ),
    (
        "Novosibirsk",
        "노보시비르스크",
        "Russia",
        "러시아",
        "Asia/Novosibirsk"
    ),
    ("Nuuk", "누크", "Greenland", "그린란드", "America/Nuuk"),
    ("Osaka", "오사카", "Japan", "일본", "Asia/Tokyo"),
    ("Oslo", "오슬로", "Norway", "노르웨이", "Europe/Oslo"),
    ("Ottawa", "오타와", "Canada", "캐나다", "America/Toronto"),
    (
        "Panama City",
        "파나마시티",
        "Panama",
        "파나마",
        "America/Panama"
    ),
    ("Paris", "파리", "France", "프랑스", "Europe/Paris"),
    (
        "Perth",
        "퍼스",
        "Australia",
        "오스트레일리아",
        "Australia/Perth"
    ),
    (
        "Philadelphia",
        "필라델피아",
        "United States",
        "미국",
        "America/New_York"
    ),
    (
        "Phnom Penh",
        "프놈펜",
        "Cambodia",
        "캄보디아",
        "Asia/Phnom_Penh"
    ),
    (
        "Phoenix",
        "피닉스",
        "United States",
        "미국",
        "America/Phoenix"
    ),
    (
        "Port Moresby",
        "포트모르즈비",
        "Papua New Guinea",
        "파푸아뉴기니",
        "Pacific/Port_Moresby"
    ),
    ("Porto", "포르투", "Portugal", "포르투갈", "Europe/Lisbon"),
    ("Prague", "프라하", "Czechia", "체코", "Europe/Prague"),
    (
        "Pyongyang",
        "평양",
        "North Korea",
        "조선민주주의인민공화국",
        "Asia/Pyongyang"
    ),
    ("Quito", "키토", "Ecuador", "에콰도르", "America/Guayaquil"),
    (
        "Reykjavík",
        "레이캬비크",
        "Iceland",
        "아이슬란드",
        "Atlantic/Reykjavik"
    ),
    ("Riga", "리가", "Latvia", "라트비아", "Europe/Riga"),
    (
        "Rio de Janeiro",
        "리우데자네이루",
        "Brazil",
        "브라질",
        "America/Sao_Paulo"
    ),
    (
        "Riyadh",
        "리야드",
        "Saudi Arabia",
        "사우디아라비아",
        "Asia/Riyadh"
    ),
    ("Rome", "로마", "Italy", "이탈리아", "Europe/Rome"),
    (
        "Salt Lake City",
        "솔트레이크시티",
        "United States",
        "미국",
        "America/Denver"
    ),
    (
        "San Diego",
        "샌디에이고",
        "United States",
        "미국",
        "America/Los_Angeles"
    ),
    (
        "San Francisco",
        "샌프란시스코",
        "United States",
        "미국",
        "America/Los_Angeles"
    ),
    (
        "San José",
        "산호세",
        "Costa Rica",
        "코스타리카",
        "America/Costa_Rica"
    ),
    (
        "San Juan",
        "산후안",
        "Puerto Rico",
        "푸에르토리코",
        "America/Puerto_Rico"
    ),
    ("Santiago", "산티아고", "Chile", "칠레", "America/Santiago"),
    (
        "Santo Domingo",
        "산토도밍고",
        "Dominican Republic",
        "도미니카 공화국",
        "America/Santo_Domingo"
    ),
    ("Sapporo", "삿포로", "Japan", "일본", "Asia/Tokyo"),
    (
        "Seattle",
        "시애틀",
        "United States",
        "미국",
        "America/Los_Angeles"
    ),
    ("Seoul", "서울", "South Korea", "대한민국", "Asia/Seoul"),
    ("Shanghai", "상하이", "China", "중국", "Asia/Shanghai"),
    ("Shenzhen", "선전", "China", "중국", "Asia/Shanghai"),
    (
        "Singapore",
        "싱가포르",
        "Singapore",
        "싱가포르",
        "Asia/Singapore"
    ),
    ("Sofia", "소피아", "Bulgaria", "불가리아", "Europe/Sofia"),
    (
        "St. John's",
        "세인트존스",
        "Canada",
        "캐나다",
        "America/St_Johns"
    ),
    (
        "St. Petersburg",
        "상트페테르부르크",
        "Russia",
        "러시아",
        "Europe/Moscow"
    ),
    (
        "Stockholm",
        "스톡홀름",
        "Sweden",
        "스웨덴",
        "Europe/Stockholm"
    ),
    ("Suva", "수바", "Fiji", "피지", "Pacific/Fiji"),
    (
        "Sydney",
        "시드니",
        "Australia",
        "오스트레일리아",
        "Australia/Sydney"
    ),
    (
        "São Paulo",
        "상파울루",
        "Brazil",
        "브라질",
        "America/Sao_Paulo"
    ),
    ("Taipei", "타이베이", "Taiwan", "대만", "Asia/Taipei"),
    ("Tallinn", "탈린", "Estonia", "에스토니아", "Europe/Tallinn"),
    (
        "Tashkent",
        "타슈켄트",
        "Uzbekistan",
        "우즈베키스탄",
        "Asia/Tashkent"
    ),
    ("Tbilisi", "트빌리시", "Georgia", "조지아", "Asia/Tbilisi"),
    ("Tehran", "테헤란", "Iran", "이란", "Asia/Tehran"),
    (
        "Tel Aviv",
        "텔아비브",
        "Israel",
        "이스라엘",
        "Asia/Jerusalem"
    ),
    ("Thimphu", "팀푸", "Bhutan", "부탄", "Asia/Thimphu"),
    ("Tijuana", "티후아나", "Mexico", "멕시코", "America/Tijuana"),
    ("Tokyo", "도쿄", "Japan", "일본", "Asia/Tokyo"),
    (
        "Tongatapu",
        "통가타푸",
        "Tonga",
        "통가",
        "Pacific/Tongatapu"
    ),
    ("Toronto", "토론토", "Canada", "캐나다", "America/Toronto"),
    ("Tunis", "튀니스", "Tunisia", "튀니지", "Africa/Tunis"),
    (
        "Ulaanbaatar",
        "울란바토르",
        "Mongolia",
        "몽골",
        "Asia/Ulaanbaatar"
    ),
    ("Ulsan", "울산", "South Korea", "대한민국", "Asia/Seoul"),
    (
        "Vancouver",
        "밴쿠버",
        "Canada",
        "캐나다",
        "America/Vancouver"
    ),
    ("Vienna", "빈", "Austria", "오스트리아", "Europe/Vienna"),
    ("Vientiane", "비엔티안", "Laos", "라오스", "Asia/Vientiane"),
    (
        "Vilnius",
        "빌뉴스",
        "Lithuania",
        "리투아니아",
        "Europe/Vilnius"
    ),
    (
        "Vladivostok",
        "블라디보스토크",
        "Russia",
        "러시아",
        "Asia/Vladivostok"
    ),
    ("Warsaw", "바르샤바", "Poland", "폴란드", "Europe/Warsaw"),
    (
        "Washington, D.C.",
        "워싱턴 D.C.",
        "United States",
        "미국",
        "America/New_York"
    ),
    (
        "Wellington",
        "웰링턴",
        "New Zealand",
        "뉴질랜드",
        "Pacific/Auckland"
    ),
    ("Winnipeg", "위니펙", "Canada", "캐나다", "America/Winnipeg"),
    ("Yakutsk", "야쿠츠크", "Russia", "러시아", "Asia/Yakutsk"),
    ("Yangon", "양곤", "Myanmar", "미얀마", "Asia/Yangon"),
    (
        "Yekaterinburg",
        "예카테린부르크",
        "Russia",
        "러시아",
        "Asia/Yekaterinburg"
    ),
    ("Yerevan", "예레반", "Armenia", "아르메니아", "Asia/Yerevan"),
    (
        "Zagreb",
        "자그레브",
        "Croatia",
        "크로아티아",
        "Europe/Zagreb"
    ),
    ("Zurich", "취리히", "Switzerland", "스위스", "Europe/Zurich"),
];

/// Cities matching a query (English, Korean, 초성, country or IANA id),
/// prefix matches first. An empty query gives all of them.
#[must_use]
pub fn search(q: &str) -> Vec<&'static City> {
    let q = q.trim();
    if q.is_empty() {
        return CITIES.iter().collect();
    }
    let ql = q.to_lowercase();
    let mut scored: Vec<(u8, &City)> = CITIES
        .iter()
        .filter_map(|c| {
            let fields = [
                c.en.to_lowercase(),
                c.ko.to_string(),
                c.country_en.to_lowercase(),
                c.country_ko.to_string(),
                c.tz.to_lowercase(),
            ];
            let mut best: Option<u8> = None;
            for (i, f) in fields.iter().enumerate() {
                if f.starts_with(&ql) {
                    best = best.min(Some(to_int::<u8>(i))).or(Some(to_int::<u8>(i)));
                } else if f.contains(&ql) {
                    best = Some(best.map_or(10 + to_int::<u8>(i), |b| b.min(10 + to_int::<u8>(i))));
                }
            }
            if best.is_none() && ql.chars().all(is_initial) {
                let ini: String =
                    c.ko.chars()
                        .map(|ch| glasslet_memo_core::search::initial(ch).unwrap_or(ch))
                        .collect();
                if ini.starts_with(&ql) {
                    best = Some(1);
                } else if ini.contains(&ql) {
                    best = Some(11);
                }
            }
            best.map(|b| (b, c))
        })
        .collect();
    scored.sort_by_key(|(b, c)| (*b, c.ko.chars().count()));
    scored.into_iter().map(|(_, c)| c).collect()
}

fn is_initial(c: char) -> bool {
    ('ㄱ'..='ㅎ').contains(&c)
}

/// The city a zone is named after (Europe/London → London), else the
/// first city in it.
#[must_use]
pub fn by_tz(tz: &str) -> Option<&'static City> {
    let last = tz.rsplit('/').next().unwrap_or(tz).replace('_', " ");
    CITIES
        .iter()
        .find(|c| c.tz == tz && c.en == last)
        .or_else(|| CITIES.iter().find(|c| c.tz == tz))
}

/// A name for a zone: the city's, else the last part of the id.
#[must_use]
pub fn name_of(tz: &str, lang: &str) -> String {
    match by_tz(tz) {
        Some(c) if lang == "ko" => c.ko.to_string(),
        Some(c) => c.en.to_string(),
        None => tz.rsplit('/').next().unwrap_or(tz).replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_zones_exist() {
        assert!(CITIES.len() >= 200, "{}", CITIES.len());
        for w in CITIES.windows(2) {
            assert!(
                w[0].en.to_lowercase() <= w[1].en.to_lowercase(),
                "{} > {}",
                w[0].en,
                w[1].en
            );
        }
        for c in CITIES {
            assert!(crate::zone::valid(c.tz), "{} {}", c.en, c.tz);
        }
    }

    #[test]
    fn finds_by_any_name() {
        assert_eq!(search("ㅅㅇ")[0].en, "Seoul");
        assert_eq!(search("tokyo")[0].tz, "Asia/Tokyo");
        assert_eq!(search("뉴욕")[0].en, "New York");
        assert!(
            search("Asia/Kolkata")
                .iter()
                .any(|c| c.country_en == "India")
        );
        assert!(
            search("new")
                .iter()
                .take(3)
                .all(|c| c.en.to_lowercase().starts_with("new") || c.country_en.starts_with("New"))
        );
        assert_eq!(name_of("Etc/GMT+5", "en"), "GMT+5");
        assert_eq!(name_of("Europe/London", "ko"), "런던");
        assert_eq!(name_of("Asia/Seoul", "en"), "Seoul");
    }
}

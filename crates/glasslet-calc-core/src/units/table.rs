//! Unit table generated from `QCalc` `src/constants/UnitBaseData.ts`
//! (16 categories, 175 units). Linear units hold how many base units one
//! unit is; temperatures hold `unit = celsius × a + b`.
//! Edit here when `QCalc`'s table changes; keep the order (the first two units are the defaults).

use super::{Category, Scale, Unit};

pub static CATEGORIES: &[Category] = &[
    Category {
        id: "length",
        name: "Length",
        units: &[
            Unit {
                id: "pm",
                desc: "Picometer",
                scale: Scale::Linear("0.000000000001"),
            },
            Unit {
                id: "nm",
                desc: "Nanometer",
                scale: Scale::Linear("0.000000001"),
            },
            Unit {
                id: "μm",
                desc: "Micrometer",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "mm",
                desc: "Millimeter",
                scale: Scale::Linear("0.001"),
            },
            Unit {
                id: "cm",
                desc: "Centimeter",
                scale: Scale::Linear("0.01"),
            },
            Unit {
                id: "m",
                desc: "Meter",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "km",
                desc: "Kilometer",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "in",
                desc: "Inch",
                scale: Scale::Linear("0.0254"),
            },
            Unit {
                id: "ft",
                desc: "Foot",
                scale: Scale::Linear("0.3048"),
            },
            Unit {
                id: "yd",
                desc: "Yard",
                scale: Scale::Linear("0.9144"),
            },
            Unit {
                id: "mi",
                desc: "Mile",
                scale: Scale::Linear("1609.344"),
            },
            Unit {
                id: "chi",
                desc: "Ch'i (Inch)",
                scale: Scale::Linear("0.0303"),
            },
            Unit {
                id: "chok",
                desc: "Ch'ŏk (Foot)",
                scale: Scale::Linear("0.303"),
            },
            Unit {
                id: "chg",
                desc: "Chang (Fathom)",
                scale: Scale::Linear("3.03"),
            },
            Unit {
                id: "ri",
                desc: "Ri (Village Distance)",
                scale: Scale::Linear("393"),
            },
            Unit {
                id: "au",
                desc: "Astronomical Unit",
                scale: Scale::Linear("149597870700"),
            },
            Unit {
                id: "ly",
                desc: "Light Year",
                scale: Scale::Linear("9460730472580800"),
            },
            Unit {
                id: "pc",
                desc: "Parsec",
                scale: Scale::Linear("30856775814913672"),
            },
        ],
    },
    Category {
        id: "area",
        name: "Area",
        units: &[
            Unit {
                id: "mm²",
                desc: "Square Millimeter",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "cm²",
                desc: "Square Centimeter",
                scale: Scale::Linear("0.0001"),
            },
            Unit {
                id: "m²",
                desc: "Square Meter",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "km²",
                desc: "Square Kilometer",
                scale: Scale::Linear("1000000"),
            },
            Unit {
                id: "in²",
                desc: "Square Inch",
                scale: Scale::Linear("0.00064516"),
            },
            Unit {
                id: "ft²",
                desc: "Square Foot",
                scale: Scale::Linear("0.09290304"),
            },
            Unit {
                id: "yd²",
                desc: "Square Yard",
                scale: Scale::Linear("0.83612736"),
            },
            Unit {
                id: "mi²",
                desc: "Square Mile",
                scale: Scale::Linear("2589988.110336"),
            },
            Unit {
                id: "ha",
                desc: "Hectare",
                scale: Scale::Linear("10000"),
            },
            Unit {
                id: "a",
                desc: "Are",
                scale: Scale::Linear("100"),
            },
            Unit {
                id: "ac",
                desc: "Acre",
                scale: Scale::Linear("4046.8564224"),
            },
            Unit {
                id: "py",
                desc: "Pyeong",
                scale: Scale::Linear("3.3025"),
            },
            Unit {
                id: "tb",
                desc: "Tanbo (Are)",
                scale: Scale::Linear("330.58"),
            },
            Unit {
                id: "k",
                desc: "Kyŏl (Hectare)",
                scale: Scale::Linear("3305.8"),
            },
        ],
    },
    Category {
        id: "volume",
        name: "Volume",
        units: &[
            Unit {
                id: "mm³",
                desc: "Cubic Millimeter",
                scale: Scale::Linear("0.000000001"),
            },
            Unit {
                id: "cm³",
                desc: "Cubic Centimeter",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "m³",
                desc: "Cubic Meter",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "km³",
                desc: "Cubic Kilometer",
                scale: Scale::Linear("1000000000"),
            },
            Unit {
                id: "in³",
                desc: "Cubic Inch",
                scale: Scale::Linear("0.000016387064"),
            },
            Unit {
                id: "ft³",
                desc: "Cubic Foot",
                scale: Scale::Linear("0.028316846592"),
            },
            Unit {
                id: "yd³",
                desc: "Cubic Yard",
                scale: Scale::Linear("0.764554857984"),
            },
            Unit {
                id: "mi³",
                desc: "Cubic Mile",
                scale: Scale::Linear("4168181825.44058"),
            },
            Unit {
                id: "ml",
                desc: "Milliliter",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "l",
                desc: "Liter",
                scale: Scale::Linear("0.001"),
            },
            Unit {
                id: "kl",
                desc: "Kiloliter",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "gal",
                desc: "Gallon",
                scale: Scale::Linear("0.003785411784"),
            },
            Unit {
                id: "toe",
                desc: "Toe (Liter)",
                scale: Scale::Linear("0.0018"),
            },
            Unit {
                id: "mal",
                desc: "Mal (Decaliter)",
                scale: Scale::Linear("0.018"),
            },
            Unit {
                id: "seom",
                desc: "Sŏm (Hectoliter)",
                scale: Scale::Linear("0.18"),
            },
        ],
    },
    Category {
        id: "weight",
        name: "Weight",
        units: &[
            Unit {
                id: "g",
                desc: "Gram",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "kg",
                desc: "Kilogram",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "mg",
                desc: "Milligram",
                scale: Scale::Linear("0.001"),
            },
            Unit {
                id: "oz",
                desc: "Ounce",
                scale: Scale::Linear("28.349523125"),
            },
            Unit {
                id: "lb",
                desc: "Pound",
                scale: Scale::Linear("453.59237"),
            },
            Unit {
                id: "ton",
                desc: "Ton",
                scale: Scale::Linear("1000000"),
            },
            Unit {
                id: "geun",
                desc: "Geun (Catty)",
                scale: Scale::Linear("600"),
            },
            Unit {
                id: "nyang",
                desc: "Nyang (Tael)",
                scale: Scale::Linear("37.5"),
            },
            Unit {
                id: "don",
                desc: "Don (Mace)",
                scale: Scale::Linear("3.75"),
            },
            Unit {
                id: "jeon",
                desc: "Jeon (Candareen)",
                scale: Scale::Linear("0.375"),
            },
            Unit {
                id: "gwan",
                desc: "Gwan (Kwan)",
                scale: Scale::Linear("3750"),
            },
        ],
    },
    Category {
        id: "angle",
        name: "Angle",
        units: &[
            Unit {
                id: "deg",
                desc: "Degree",
                scale: Scale::Linear("0.017453292519943295"),
            },
            Unit {
                id: "μrad",
                desc: "Microradian",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "grad",
                desc: "Gradian",
                scale: Scale::Linear("0.015707963267948967"),
            },
            Unit {
                id: "rad",
                desc: "Radian",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "amin",
                desc: "Minute of arc",
                scale: Scale::Linear("0.0002908882086657216"),
            },
            Unit {
                id: "asec",
                desc: "Second of arc",
                scale: Scale::Linear("0.00000484813681109536"),
            },
        ],
    },
    Category {
        id: "temp",
        name: "Temperature",
        units: &[
            Unit {
                id: "°C",
                desc: "Celsius",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "°F",
                desc: "Fahrenheit",
                scale: Scale::Affine("1.8", "32"),
            },
            Unit {
                id: "K",
                desc: "Kelvin",
                scale: Scale::Affine("1", "273.15"),
            },
            Unit {
                id: "°R",
                desc: "Rankine",
                scale: Scale::Affine("1.8", "491.67"),
            },
            Unit {
                id: "°De",
                desc: "Delisle",
                scale: Scale::Affine("-1.5", "150"),
            },
            Unit {
                id: "°N",
                desc: "Newton",
                scale: Scale::Affine("0.33", "0"),
            },
            Unit {
                id: "°Rø",
                desc: "Rømer",
                scale: Scale::Affine("0.525", "7.5"),
            },
            Unit {
                id: "°Ré",
                desc: "Réaumur",
                scale: Scale::Affine("0.8", "0"),
            },
        ],
    },
    Category {
        id: "energy",
        name: "Energy",
        units: &[
            Unit {
                id: "J",
                desc: "Joule",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "kJ",
                desc: "Kilojoule",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "MJ",
                desc: "Megajoule",
                scale: Scale::Linear("1000000"),
            },
            Unit {
                id: "GJ",
                desc: "Gigajoule",
                scale: Scale::Linear("1000000000"),
            },
            Unit {
                id: "cal",
                desc: "Calorie",
                scale: Scale::Linear("4.184"),
            },
            Unit {
                id: "kcal",
                desc: "Kilocalorie",
                scale: Scale::Linear("4184"),
            },
            Unit {
                id: "Wh",
                desc: "Watt-hour",
                scale: Scale::Linear("3600"),
            },
            Unit {
                id: "kWh",
                desc: "Kilowatt-hour",
                scale: Scale::Linear("3600000"),
            },
            Unit {
                id: "MWh",
                desc: "Megawatt-hour",
                scale: Scale::Linear("3600000000"),
            },
            Unit {
                id: "GWh",
                desc: "Gigawatt-hour",
                scale: Scale::Linear("3600000000000"),
            },
            Unit {
                id: "eV",
                desc: "Electronvolt",
                scale: Scale::Linear("1.602176634e-19"),
            },
            Unit {
                id: "keV",
                desc: "Kiloelectronvolt",
                scale: Scale::Linear("1.602176634e-16"),
            },
            Unit {
                id: "MeV",
                desc: "Megaelectronvolt",
                scale: Scale::Linear("1.602176634e-13"),
            },
            Unit {
                id: "GeV",
                desc: "Gigaelectronvolt",
                scale: Scale::Linear("1.602176634e-10"),
            },
            Unit {
                id: "BTU",
                desc: "British Thermal Unit",
                scale: Scale::Linear("1055.06"),
            },
            Unit {
                id: "erg",
                desc: "Erg",
                scale: Scale::Linear("0.0000001"),
            },
        ],
    },
    Category {
        id: "force",
        name: "Force",
        units: &[
            Unit {
                id: "N",
                desc: "Newton",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "kN",
                desc: "Kilonewton",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "dyn",
                desc: "Dyne",
                scale: Scale::Linear("0.00001"),
            },
            Unit {
                id: "lbf",
                desc: "Pound-force",
                scale: Scale::Linear("4.44822"),
            },
            Unit {
                id: "kgf",
                desc: "Kilogram-force",
                scale: Scale::Linear("9.80665"),
            },
        ],
    },
    Category {
        id: "time",
        name: "Time",
        units: &[
            Unit {
                id: "ps",
                desc: "Picosecond",
                scale: Scale::Linear("0.000000000001"),
            },
            Unit {
                id: "ns",
                desc: "Nanosecond",
                scale: Scale::Linear("0.000000001"),
            },
            Unit {
                id: "μs",
                desc: "Microsecond",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "ms",
                desc: "Millisecond",
                scale: Scale::Linear("0.001"),
            },
            Unit {
                id: "s",
                desc: "Second",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "m",
                desc: "Minute",
                scale: Scale::Linear("60"),
            },
            Unit {
                id: "h",
                desc: "Hour",
                scale: Scale::Linear("3600"),
            },
            Unit {
                id: "d",
                desc: "Day",
                scale: Scale::Linear("86400"),
            },
            Unit {
                id: "w",
                desc: "Week",
                scale: Scale::Linear("604800"),
            },
            Unit {
                id: "mon",
                desc: "Month",
                scale: Scale::Linear("2628000"),
            },
            Unit {
                id: "year",
                desc: "Year",
                scale: Scale::Linear("31536000"),
            },
            Unit {
                id: "decade",
                desc: "Decade",
                scale: Scale::Linear("315360000"),
            },
            Unit {
                id: "century",
                desc: "Century",
                scale: Scale::Linear("3153600000"),
            },
        ],
    },
    Category {
        id: "speed",
        name: "Speed",
        units: &[
            Unit {
                id: "km/h",
                desc: "Kilometer per Hour",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "m/s",
                desc: "Meter per Second",
                scale: Scale::Linear("3.6"),
            },
            Unit {
                id: "ft/s",
                desc: "Foot per Second",
                scale: Scale::Linear("1.09728"),
            },
            Unit {
                id: "mi/h",
                desc: "Mile per Hour",
                scale: Scale::Linear("1.609344"),
            },
            Unit {
                id: "knot",
                desc: "Knot",
                scale: Scale::Linear("1.852"),
            },
        ],
    },
    Category {
        id: "pressure",
        name: "Pressure",
        units: &[
            Unit {
                id: "Pa",
                desc: "Pascal",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "hPa",
                desc: "Hectopascal",
                scale: Scale::Linear("100"),
            },
            Unit {
                id: "kPa",
                desc: "Kilopascal",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "MPa",
                desc: "Megapascal",
                scale: Scale::Linear("1000000"),
            },
            Unit {
                id: "bar",
                desc: "Bar",
                scale: Scale::Linear("100000"),
            },
            Unit {
                id: "psi",
                desc: "Pound per Square Inch",
                scale: Scale::Linear("6894.75729316836"),
            },
            Unit {
                id: "ksi",
                desc: "Kilopound per Square Inch",
                scale: Scale::Linear("6894757.29316836"),
            },
        ],
    },
    Category {
        id: "data",
        name: "Data",
        units: &[
            Unit {
                id: "B",
                desc: "Byte",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "kiB",
                desc: "Kibibyte (1024 Bytes)",
                scale: Scale::Linear("1024"),
            },
            Unit {
                id: "kB",
                desc: "Kilobyte (1000 Bytes)",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "MiB",
                desc: "Mebibyte (1024 Kibibytes)",
                scale: Scale::Linear("1048576"),
            },
            Unit {
                id: "MB",
                desc: "Megabyte (1000 Kilobytes)",
                scale: Scale::Linear("1000000"),
            },
            Unit {
                id: "GiB",
                desc: "Gibibyte (1024 Mebibytes)",
                scale: Scale::Linear("1073741824"),
            },
            Unit {
                id: "GB",
                desc: "Gigabyte (1000 Megabytes)",
                scale: Scale::Linear("1000000000"),
            },
            Unit {
                id: "TiB",
                desc: "Tebibyte (1024 Gibibytes)",
                scale: Scale::Linear("1099511627776"),
            },
            Unit {
                id: "TB",
                desc: "Terabyte (1000 Gigabytes)",
                scale: Scale::Linear("1000000000000"),
            },
            Unit {
                id: "PiB",
                desc: "Pebibyte (1024 Tebibytes)",
                scale: Scale::Linear("1125899906842624"),
            },
            Unit {
                id: "PB",
                desc: "Petabyte (1000 Terabytes)",
                scale: Scale::Linear("1000000000000000"),
            },
            Unit {
                id: "EiB",
                desc: "Exbibyte (1024 Pebibytes)",
                scale: Scale::Linear("1152921504606846976"),
            },
            Unit {
                id: "EB",
                desc: "Exabyte (1000 Petabytes)",
                scale: Scale::Linear("1000000000000000000"),
            },
            Unit {
                id: "ZiB",
                desc: "Zebibyte (1024 Exbibytes)",
                scale: Scale::Linear("1180591620717411303424"),
            },
            Unit {
                id: "ZB",
                desc: "Zettabyte (1000 Exabytes)",
                scale: Scale::Linear("1000000000000000000000"),
            },
            Unit {
                id: "YiB",
                desc: "Yobibyte (1024 Zebibytes)",
                scale: Scale::Linear("1208925819614629174706176"),
            },
            Unit {
                id: "YB",
                desc: "Yottabyte (1000 Zettabytes)",
                scale: Scale::Linear("1000000000000000000000000"),
            },
            Unit {
                id: "n",
                desc: "Nibble",
                scale: Scale::Linear("0.5"),
            },
            Unit {
                id: "b",
                desc: "Bit",
                scale: Scale::Linear("0.125"),
            },
            Unit {
                id: "kib",
                desc: "Kibibit (1024 Bits)",
                scale: Scale::Linear("128"),
            },
            Unit {
                id: "kb",
                desc: "Kilobit (1000 Bits)",
                scale: Scale::Linear("125"),
            },
            Unit {
                id: "Mib",
                desc: "Mebibit (1024 Kibibits)",
                scale: Scale::Linear("131072"),
            },
            Unit {
                id: "Mb",
                desc: "Megabit (1000 Kilobits)",
                scale: Scale::Linear("125000"),
            },
            Unit {
                id: "Gib",
                desc: "Gibibit (1024 Mebibits)",
                scale: Scale::Linear("134217728"),
            },
            Unit {
                id: "Gb",
                desc: "Gigabit (1000 Megabits)",
                scale: Scale::Linear("125000000"),
            },
            Unit {
                id: "Tib",
                desc: "Tebibit (1024 Gibibits)",
                scale: Scale::Linear("137438953472"),
            },
            Unit {
                id: "Tb",
                desc: "Terabit (1000 Gigabits)",
                scale: Scale::Linear("125000000000"),
            },
            Unit {
                id: "Pib",
                desc: "Pebibit (1024 Tebibits)",
                scale: Scale::Linear("140737488355328"),
            },
            Unit {
                id: "Pb",
                desc: "Petabit (1000 Terabits)",
                scale: Scale::Linear("125000000000000"),
            },
            Unit {
                id: "Eib",
                desc: "Exbibit (1024 Pebibits)",
                scale: Scale::Linear("144115188075855872"),
            },
            Unit {
                id: "Eb",
                desc: "Exabit (1000 Petabits)",
                scale: Scale::Linear("125000000000000000"),
            },
            Unit {
                id: "Zib",
                desc: "Zebibit (1024 Exbibits)",
                scale: Scale::Linear("147573952589676412928"),
            },
            Unit {
                id: "Zb",
                desc: "Zettabit (1000 Exabits)",
                scale: Scale::Linear("125000000000000000000"),
            },
            Unit {
                id: "Yib",
                desc: "Yobibit (1024 Zebibits)",
                scale: Scale::Linear("151115727451828646838272"),
            },
            Unit {
                id: "Yb",
                desc: "Yottabit (1000 Zettabits)",
                scale: Scale::Linear("125000000000000000000000"),
            },
        ],
    },
    Category {
        id: "frequency",
        name: "Frequency",
        units: &[
            Unit {
                id: "Hz",
                desc: "Hertz",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "kHz",
                desc: "Kilohertz",
                scale: Scale::Linear("1000"),
            },
            Unit {
                id: "MHz",
                desc: "Megahertz",
                scale: Scale::Linear("1000000"),
            },
            Unit {
                id: "GHz",
                desc: "Gigahertz",
                scale: Scale::Linear("1000000000"),
            },
            Unit {
                id: "THz",
                desc: "Terahertz",
                scale: Scale::Linear("1000000000000"),
            },
        ],
    },
    Category {
        id: "luminance",
        name: "Luminance",
        units: &[
            Unit {
                id: "cd/m²",
                desc: "Candela per square meter",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "nit",
                desc: "Nit",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "stb",
                desc: "Stilb",
                scale: Scale::Linear("10000"),
            },
            Unit {
                id: "asb",
                desc: "Apostilb",
                scale: Scale::Linear("0.31831"),
            },
            Unit {
                id: "lmb",
                desc: "Lambert",
                scale: Scale::Linear("3183.1"),
            },
            Unit {
                id: "ftl",
                desc: "Foot-lambert",
                scale: Scale::Linear("3.4262591"),
            },
        ],
    },
    Category {
        id: "illuminance",
        name: "Illuminance",
        units: &[
            Unit {
                id: "lx",
                desc: "Lux",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "ph",
                desc: "Phot",
                scale: Scale::Linear("10000"),
            },
            Unit {
                id: "fc",
                desc: "Foot-candle",
                scale: Scale::Linear("10.76391"),
            },
        ],
    },
    Category {
        id: "electricCharge",
        name: "Electric charge",
        units: &[
            Unit {
                id: "pC",
                desc: "Picocoulomb",
                scale: Scale::Linear("0.000000000001"),
            },
            Unit {
                id: "nC",
                desc: "Nanocoulomb",
                scale: Scale::Linear("0.000000001"),
            },
            Unit {
                id: "μC",
                desc: "Microcoulomb",
                scale: Scale::Linear("0.000001"),
            },
            Unit {
                id: "mC",
                desc: "Millicoulomb",
                scale: Scale::Linear("0.001"),
            },
            Unit {
                id: "C",
                desc: "Coulomb",
                scale: Scale::Linear("1"),
            },
            Unit {
                id: "mAh",
                desc: "Milliampere-hour",
                scale: Scale::Linear("3.6"),
            },
            Unit {
                id: "Ah",
                desc: "Ampere-hour",
                scale: Scale::Linear("3600"),
            },
            Unit {
                id: "e",
                desc: "Elementary Charge",
                scale: Scale::Linear("1.602176634e-19"),
            },
        ],
    },
];

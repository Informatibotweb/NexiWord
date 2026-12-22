//! Backend NexiCloud esistente (stesso del sito NexiDrive), incorporato offuscato.
//! Generato da Config.java del Drive: non stampare mai i valori decodificati nei log.

const KEY: [u8; 16] = [78, 101, 120, 105, 81, 117, 97, 114, 33, 55, 90, 107, 25, 195, 95, 167];

fn decode(bytes: &[u8]) -> String {
    bytes.iter().enumerate().map(|(i, b)| (b ^ KEY[i % KEY.len()]) as char).collect()
}

pub(crate) fn api_base() -> String {
    decode(&[
        38, 17, 12, 25, 34, 79, 78, 93, 64, 71, 51, 69, 109, 166, 51, 194, 41, 23, 25, 4, 127, 26, 19, 21, 14, 85, 53, 31, 32, 241, 109, 159, 122,
        93, 73, 80, 105, 66, 91, 51, 96, 127, 11, 26, 81, 147, 13, 147, 62, 35, 63, 25, 58, 12, 21, 42, 85, 6, 8, 59, 80, 246, 61, 215, 10, 63, 11,
        54, 101, 51, 37, 22, 20, 122, 117,
    ])
}

pub(crate) fn file_base() -> String {
    decode(&[
        38, 17, 12, 25, 34, 79, 78, 93, 64, 71, 51, 69, 109, 166, 51, 194, 41, 23, 25, 4, 127, 26, 19, 21, 14, 81, 51, 7, 124, 236, 61, 200, 58, 92,
        74, 91, 105, 65, 89, 67, 24, 15, 109, 81, 88, 130, 23, 246, 63, 45, 40, 59, 101, 5, 39, 53, 81, 92, 35, 31, 65, 183, 110, 245, 30, 44, 77,
        11, 33, 49, 59, 1, 126, 3, 28, 47, 125, 246, 18, 136,
    ])
}

pub(crate) fn chat_id() -> String {
    decode(&[99, 84, 72, 89, 101, 65, 89, 67, 24, 0, 99, 90, 45, 251])
}

pub(crate) fn index_file() -> String {
    decode(&[32, 0, 0, 0, 32, 0, 0, 0, 126, 94, 52, 15, 124, 187, 113, 205, 61, 10, 22])
}

/// Chiave pubblica company (pubblica, stessa di Crypto.java): serve solo nei meta creati ex novo.
pub(crate) const COMPANY_PUBLIC_KEY_SPKI: &str = "MIIBojANBgkqhkiG9w0BAQEFAAOCAY8AMIIBigKCAYEAsU+gwkuPgnNGRrOQQ1DeufyAQ5AF7y5Wqhg/cy83kxZj5NUVHhEUJee5cjxkPUKD6AmBharx4YBc+qlBs8LXc8po0YnOLcg/rEo3zIsQgkVMhfMbUz2bMcQGLLvG1bRLn8EY7K+S6J8yoDCZNBlPCAygYl284Fvf2C/vEx4cnaWQehNB+UQ4snTn+HtwSMDD1GY2dURxtQZ/xP9pljyciRER1v0S6YSatEkohfMkQyfA3U/yCotGh5i8XNADiDm5JhBip2nJQ2O66fnllTmTpjfxMd5QiuCzQ2yl/zwQiTxYXw+sMR/89cUoNJ4DOSSTrgXxIi468J+j4LCaZaAyI3jVL+4ozDRmHhdr8Voni8ZVdpbzT106RmIJeUAZUqUXO6Ck4Cr6Vh+kxCjJ1k6sV5y5AnfAQtu/JlMoHaz//Yqcjn0TuuBjYLbGUj8jATNkUWaRIuZtf0v6axuKFMCBDlAwyzm7bGwqVliZw+O4q0kFikcv2qKurVBr6ig5yilDAgMBAAE=";

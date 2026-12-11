SELECT src, at, version, os, SUM(count) AS veces
FROM crashes
WHERE day >= date('now', '-30 day')
GROUP BY src, at, version, os
ORDER BY veces DESC
LIMIT 50

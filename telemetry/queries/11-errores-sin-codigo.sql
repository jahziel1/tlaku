SELECT place, SUM(count) AS veces
FROM errors
WHERE code = 'uncoded' AND day >= date('now', '-30 day')
GROUP BY place
ORDER BY veces DESC
LIMIT 50
